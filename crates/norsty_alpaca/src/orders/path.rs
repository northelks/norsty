//! The order path of one named account.

use std::collections::VecDeque;
use std::path::PathBuf;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use norsty_market::clock::wall_ms;

use crate::BrokerError;
use crate::orders::broker::{Broker, BrokerOrder, OrderKind, OrderRequest, Position, Side};
use crate::orders::ids;
use crate::orders::journal::Journal;
use crate::orders::limits::{LimitHit, Limits};

/// Where an account's orders go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Venue {
    Emu,
    Paper,
    Live,
}

/// A named account: its venue, limits and folder (journal, halt, confirmations).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountConf {
    pub name: String,
    pub venue: Venue,
    pub limits: Limits,
    pub dir: PathBuf,
}

impl AccountConf {
    /// `<data>/orders/<name>`.
    pub fn new(data: &std::path::Path, name: &str, venue: Venue, limits: Limits) -> Self {
        Self { name: name.into(), venue, limits, dir: data.join("orders").join(name) }
    }

    pub fn halt_file(&self) -> PathBuf {
        self.dir.join("HALT")
    }
}

/// An order the path was asked to place.
#[derive(Debug, Clone)]
pub struct Intent {
    /// The strategy with its settings.
    pub strategy: String,
    /// What makes this intent unique within the strategy (the stock and the decision's time).
    pub key: String,
    pub symbol: String,
    pub side: Side,
    pub qty: f64,
    /// The price the value limits are checked at.
    pub price: f64,
    pub stop_loss: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Placed {
    /// Sent now.
    Sent(BrokerOrder),
    /// The broker already had this intent's order (a retry or a restart): nothing sent.
    Existing(BrokerOrder),
}

#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    #[error("the account {0} is halted: {1}")]
    Halted(String, String),
    #[error("the account {0} is live: no order goes to it yet")]
    Live(String),
    #[error("a limit: {0}")]
    Limit(#[from] LimitHit),
    #[error("an opening order without a stop at the broker")]
    NoStop,
    #[error("the broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("the journal: {0}")]
    Journal(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

/// The path of one account over one broker.
pub struct OrderPath<B: Broker> {
    pub account: AccountConf,
    broker: B,
    journal: Journal,
    sent: Mutex<VecDeque<i64>>,
}

impl<B: Broker> std::fmt::Debug for OrderPath<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrderPath").field("account", &self.account.name).finish_non_exhaustive()
    }
}

/// What reconciliation found and did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Reconciled {
    /// Intents written but never marked sent that the broker has: now marked sent.
    pub recovered: Vec<String>,
    /// Intents written but never sent and unknown to the broker: marked lost, not resent.
    pub lost: Vec<String>,
    /// Our open orders at the broker the journal did not know (adopted into it).
    pub adopted: Vec<String>,
    /// Open orders at the broker that are not ours (left alone, reported).
    pub foreign: Vec<String>,
    /// Positions with no stop order at the broker.
    pub unprotected: Vec<String>,
}

impl<B: Broker> OrderPath<B> {
    pub fn new(account: AccountConf, broker: B) -> std::io::Result<Self> {
        let journal = Journal::open(&account.dir.join("journal.jsonl"))?;
        // The orders-a-minute window survives a restart: it starts from the journal's intents.
        let sent: VecDeque<i64> = journal
            .entries()
            .iter()
            .filter(|e| e["kind"] == "intent")
            .filter_map(|e| e["at"].as_i64())
            .collect();
        Ok(Self { account, broker, journal, sent: Mutex::new(sent) })
    }

    pub fn broker(&self) -> &B {
        &self.broker
    }

    // ---- the halt ----

    /// The halt's reason when the account is halted.
    pub fn halted(&self) -> Option<String> {
        crate::orders::accounts::halted(&self.account)
    }

    /// Refuses when no order may leave: the account is halted or live.
    fn may_send(&self) -> Result<(), Refusal> {
        if let Some(why) = self.halted() {
            return Err(Refusal::Halted(self.account.name.clone(), why));
        }
        self.not_live()
    }

    fn not_live(&self) -> Result<(), Refusal> {
        match self.account.venue {
            Venue::Emu | Venue::Paper => Ok(()),
            Venue::Live => Err(Refusal::Live(self.account.name.clone())),
        }
    }

    /// Cancels our unfilled purchases on a halted account, each with the stop it brought; the
    /// stops of the positions stay. What is held of such a stock (the filled part, or the
    /// shares whose stop went away for the purchase) gets a stop at the same price. One order
    /// the broker cannot cancel does not stop the rest: every failure is journalled, and they
    /// come back as one refusal. Safe to repeat.
    pub async fn cancel_purchases(&self) -> Result<Vec<String>, Refusal> {
        // By the journal: another account of the user's may trade at the same broker.
        let ours: std::collections::HashSet<String> = self
            .journal
            .entries()
            .iter()
            .filter(|e| e["kind"] == "intent")
            .filter_map(|e| e["client_id"].as_str().map(String::from))
            .collect();
        let mut cancelled = Vec::new();
        let mut failed: Vec<String> = Vec::new();
        let mut reprotect: Vec<(String, f64)> = Vec::new();
        for o in self.broker.open_orders().await? {
            if !ours.contains(&o.client_id)
                || o.side == Side::Sell
                || o.is_stop()
                || o.filled_qty >= o.qty
            {
                continue;
            }
            if let Err(e) = self.broker.cancel(&o.id).await {
                self.cancel_failed(&o.id, &e, &mut failed)?;
                continue;
            }
            for leg in o.legs.iter().filter(|l| l.open()) {
                if let Err(e) = self.broker.cancel(&leg.id).await {
                    self.cancel_failed(&leg.id, &e, &mut failed)?;
                }
                reprotect.extend(leg.stop_price.map(|stop| (o.symbol.clone(), stop)));
            }
            self.journal.write(
                "cancel",
                wall_ms(),
                json!({"id": o.id, "client_id": o.client_id, "why": "halt", "filled": o.filled_qty}),
            )?;
            cancelled.push(o.id);
        }
        if !reprotect.is_empty() {
            let left = self.broker.open_orders().await?;
            for p in self.broker.positions().await?.iter().filter(|p| p.qty > 0.0) {
                let stop = reprotect.iter().find(|(symbol, _)| *symbol == p.symbol);
                let on_it = |o: &&BrokerOrder| o.open() && o.is_stop() && o.symbol == p.symbol;
                if let Some((_, stop)) = stop
                    && !left.iter().flat_map(BrokerOrder::flat).any(|o| on_it(&o))
                {
                    self.protect(p, *stop).await?;
                }
            }
        }
        if failed.is_empty() {
            Ok(cancelled)
        } else {
            Err(Refusal::Other(format!(
                "halted, but {} order(s) could not be cancelled: {}",
                failed.len(),
                failed.join(", ")
            )))
        }
    }

    fn cancel_failed(
        &self,
        id: &str,
        error: &BrokerError,
        failed: &mut Vec<String>,
    ) -> Result<(), Refusal> {
        tracing::error!(id, %error, "halt: the broker did not cancel an order");
        self.journal.write(
            "cancel_failed",
            wall_ms(),
            json!({"id": id, "why": "halt", "error": error.to_string()}),
        )?;
        failed.push(id.to_owned());
        Ok(())
    }

    // ---- placing ----

    fn orders_last_minute(&self) -> u32 {
        let now = wall_ms();
        let mut q = self.sent.lock();
        while q.front().is_some_and(|t| now - t > 60_000) {
            q.pop_front();
        }
        q.len() as u32
    }

    /// Places an intent through every guard. An order that opens or adds to a position must
    /// carry its stop, which goes to the broker with it.
    pub async fn place(&self, it: &Intent, day_pnl: f64) -> Result<Placed, Refusal> {
        if let Err(refusal) = self.may_send() {
            self.journal.write(
                "refused",
                wall_ms(),
                json!({"key": it.key, "why": refusal.to_string()}),
            )?;
            return Err(refusal);
        }
        let client_id = ids::client_id(&self.account.name, &it.strategy, &it.key);
        // Idempotence first: an intent the broker already has is never sent again.
        if let Some(o) = self.broker.by_client_id(&client_id).await? {
            self.journal.write(
                "existing",
                wall_ms(),
                json!({"client_id": client_id, "id": o.id}),
            )?;
            return Ok(Placed::Existing(o));
        }
        let positions = self.broker.positions().await?;
        let held = positions
            .iter()
            .find(|p| p.symbol.eq_ignore_ascii_case(&it.symbol))
            .map_or(0.0, |p| p.qty);
        let signed = if it.side == Side::Buy { it.qty } else { -it.qty };
        let after = held + signed;
        // Only smaller on the same side (or flat): a sale of part or all of a long, a buy of
        // part or all of a short. `signum` of 0.0 is 1.0, so the side is read from `signed`.
        let reduces =
            held != 0.0 && signed.signum() == -held.signum() && it.qty <= held.abs() + 1e-9;
        if let Err(e) = self.account.limits.check(
            &it.symbol,
            it.qty,
            it.price,
            after * it.price,
            day_pnl,
            self.orders_last_minute(),
            reduces,
        ) {
            self.journal.write(
                "refused",
                wall_ms(),
                json!({"key": it.key, "client_id": client_id, "why": e.to_string()}),
            )?;
            return Err(e.into());
        }
        if !reduces && it.stop_loss.is_none() {
            self.journal.write(
                "refused",
                wall_ms(),
                json!({"key": it.key, "client_id": client_id, "why": "no stop"}),
            )?;
            return Err(Refusal::NoStop);
        }
        let req = OrderRequest {
            client_id: client_id.clone(),
            symbol: it.symbol.to_uppercase(),
            side: it.side,
            qty: it.qty,
            kind: OrderKind::Market { stop_loss: if reduces { None } else { it.stop_loss } },
        };
        // A full close goes after the position's own exits are cancelled (a bracket's stop
        // and target would sell the shares a second time).
        if reduces && after.abs() < 1e-9 {
            for o in self.broker.open_orders().await? {
                for x in o.flat() {
                    if x.open()
                        && x.symbol.eq_ignore_ascii_case(&it.symbol)
                        && x.side == it.side
                        && (ids::ours(&o.client_id) || ids::ours(&x.client_id))
                    {
                        self.broker.cancel(&x.id).await?;
                        self.journal.write(
                            "cancel",
                            wall_ms(),
                            json!({"id": x.id, "client_id": x.client_id, "why": "the position closes"}),
                        )?;
                    }
                }
            }
        }
        // Stop may have been pressed while the broker was asked.
        self.may_send()?;
        // The intent is on disk before the send: a crash after this is reconciled by id.
        self.journal.write(
            "intent",
            wall_ms(),
            json!({"client_id": client_id, "key": it.key, "strategy": it.strategy, "order": req, "price": it.price}),
        )?;
        self.sent.lock().push_back(wall_ms());
        match self.broker.submit(&req).await {
            Ok(o) => {
                self.journal.write(
                    "sent",
                    wall_ms(),
                    json!({"client_id": client_id, "id": o.id, "status": o.status,
                        "symbol": req.symbol, "side": req.side, "qty": req.qty,
                        "stop": it.stop_loss, "strategy": it.strategy}),
                )?;
                Ok(Placed::Sent(o))
            }
            Err(e) => {
                // A refused duplicate means the broker has it: look it up instead of failing.
                if let Ok(Some(o)) = self.broker.by_client_id(&client_id).await {
                    self.journal.write("sent", wall_ms(), json!({"client_id": client_id, "id": o.id, "status": o.status, "after_error": e.to_string()}))?;
                    return Ok(Placed::Existing(o));
                }
                self.journal.write(
                    "error",
                    wall_ms(),
                    json!({"client_id": client_id, "error": e.to_string()}),
                )?;
                Err(e.into())
            }
        }
    }

    // ---- stops at the broker ----

    /// Cancels our stops of `symbol` before its position changes size: they hold the shares a
    /// sale needs, and the broker may refuse a purchase against them as a wash trade. The
    /// caller puts a stop under what is left with [`Self::protect`].
    pub async fn release(&self, symbol: &str) -> Result<usize, Refusal> {
        let mut released = 0;
        for o in self.broker.open_orders().await? {
            for x in o.flat() {
                if x.open()
                    && x.is_stop()
                    && x.symbol.eq_ignore_ascii_case(symbol)
                    && (ids::ours(&o.client_id) || ids::ours(&x.client_id))
                {
                    self.broker.cancel(&x.id).await?;
                    self.journal.write(
                        "cancel",
                        wall_ms(),
                        json!({"id": x.id, "client_id": x.client_id, "why": "the position changes size"}),
                    )?;
                    released += 1;
                }
            }
        }
        Ok(released)
    }

    /// Puts a stop at the broker under a position that has none.
    /// Works on a halted account: a stop never opens a position.
    pub async fn protect(&self, p: &Position, stop: f64) -> Result<BrokerOrder, Refusal> {
        self.not_live()?;
        let side = if p.qty > 0.0 { Side::Sell } else { Side::Buy };
        // The same stop may be needed again after it was cancelled: a used id never protects.
        let mut again = 0;
        let client_id = loop {
            let mut key = format!("{}|{}|{stop}", p.symbol, p.qty);
            if again > 0 {
                key.push_str(&format!("|{again}"));
            }
            let id = ids::client_id(&self.account.name, "protect", &key);
            match self.broker.by_client_id(&id).await? {
                Some(o) if o.open() => return Ok(o),
                Some(_) => again += 1,
                None => break id,
            }
        };
        let req = OrderRequest {
            client_id: client_id.clone(),
            symbol: p.symbol.clone(),
            side,
            qty: p.qty.abs(),
            kind: OrderKind::Stop { price: stop },
        };
        self.journal.write("intent", wall_ms(), json!({"client_id": client_id, "key": format!("protect {}", p.symbol), "strategy": "protect", "order": req}))?;
        let o = self.broker.submit(&req).await?;
        self.journal.write(
            "sent",
            wall_ms(),
            json!({"client_id": client_id, "id": o.id, "status": o.status}),
        )?;
        Ok(o)
    }

    // ---- reconciliation ----

    /// On start: the journal against the broker. Never sends an entry order.
    pub async fn reconcile(&self) -> Result<Reconciled, Refusal> {
        let entries = self.journal.entries();
        let sent: std::collections::HashSet<String> = entries
            .iter()
            .filter(|e| e["kind"] == "sent" || e["kind"] == "adopted" || e["kind"] == "lost")
            .filter_map(|e| e["client_id"].as_str().map(String::from))
            .collect();
        let known: std::collections::HashSet<String> =
            entries.iter().filter_map(|e| e["client_id"].as_str().map(String::from)).collect();
        let mut r = Reconciled::default();
        for e in entries.iter().filter(|e| e["kind"] == "intent") {
            let Some(cid) = e["client_id"].as_str() else { continue };
            if sent.contains(cid) {
                continue;
            }
            match self.broker.by_client_id(cid).await? {
                Some(o) => {
                    self.journal.write("sent", wall_ms(), json!({"client_id": cid, "id": o.id, "status": o.status, "recovered": true}))?;
                    r.recovered.push(cid.into());
                }
                None => {
                    self.journal.write("lost", wall_ms(), json!({"client_id": cid}))?;
                    r.lost.push(cid.into());
                }
            }
        }
        let orders = self.broker.open_orders().await?;
        // Top-level orders only: a bracket's legs carry the broker's own ids and belong to
        // their parent.
        for o in &orders {
            if !ids::ours(&o.client_id) {
                if o.client_id.is_empty() || !known.contains(&o.client_id) {
                    r.foreign.push(o.id.clone());
                }
                continue;
            }
            if !known.contains(&o.client_id) && !r.recovered.contains(&o.client_id) {
                self.journal.write(
                    "adopted",
                    wall_ms(),
                    json!({"client_id": o.client_id, "id": o.id}),
                )?;
                r.adopted.push(o.client_id.clone());
            }
        }
        for p in self.broker.positions().await? {
            let protected = orders
                .iter()
                .flat_map(|o| o.flat())
                .any(|o| o.open() && o.symbol.eq_ignore_ascii_case(&p.symbol) && o.is_stop());
            if p.qty != 0.0 && !protected {
                r.unprotected.push(p.symbol);
            }
        }
        self.journal.write(
            "reconciled",
            wall_ms(),
            serde_json::to_value(&r).unwrap_or_default(),
        )?;
        Ok(r)
    }
}

/// Writes the halt file of an account without a broker (`norsty halt`).
pub fn halt_file(account: &AccountConf, reason: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(&account.dir)?;
    let mut f = std::fs::File::create(account.halt_file())?;
    std::io::Write::write_all(&mut f, format!("{reason}\n").as_bytes())?;
    f.sync_all()
}
