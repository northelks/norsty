//! The order path of one named account.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::broker::{Broker, BrokerError, BrokerOrder, OrderRequest, Position, Side};
use crate::ids;
use crate::journal::Journal;
use crate::limits::{LimitHit, Limits};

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
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Intent {
    /// The strategy's build id, or `manual` for a person's order.
    pub strategy: String,
    /// What makes this intent unique within the strategy (bar time and rule; an approval id).
    pub key: String,
    pub symbol: String,
    pub side: Side,
    pub qty: f64,
    /// The price the value limits are checked at (the last price, or the limit).
    pub price: f64,
    pub limit_price: Option<f64>,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
    /// The decision's trace (M4.10): written into the journal, so a trade leads to it.
    #[serde(default)]
    pub trace_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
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
    #[error("version {0} has not been confirmed for live (type: {1})")]
    NotConfirmed(String, String),
    #[error("the clock is not checked or is off: {0}")]
    Clock(String),
    #[error(
        "live trading is locked in this build (plan 7.0): only closing orders go to a live account"
    )]
    LiveLocked,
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

/// The most the local clock may differ from the broker's, milliseconds.
pub const CLOCK_TOLERANCE_MS: i64 = 2_000;
/// How long a clock check holds for live trading.
pub const CLOCK_VALID_MS: i64 = 3_600_000;

type Now = Arc<dyn Fn() -> i64 + Send + Sync>;

/// The path of one account over one broker.
pub struct OrderPath<B: Broker> {
    pub account: AccountConf,
    broker: B,
    journal: Journal,
    now: Now,
    sent: Mutex<VecDeque<i64>>,
    clock_ok_at: Mutex<Option<i64>>,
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
        Ok(Self {
            account,
            broker,
            journal,
            // Orders go out now: the wall clock, injectable in tests.
            now: Arc::new(|| norsty_core::clock::Clock::now_ms(&norsty_core::clock::SystemClock)),
            sent: Mutex::new(sent),
            clock_ok_at: Mutex::default(),
        })
    }

    /// A different clock (tests, drills).
    pub fn with_now(mut self, now: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        self.now = Arc::new(now);
        self
    }

    pub fn broker(&self) -> &B {
        &self.broker
    }

    pub fn journal(&self) -> &Journal {
        &self.journal
    }

    fn at(&self) -> i64 {
        (self.now)()
    }

    // ---- the halt ----

    /// The halt's reason when the account is halted.
    pub fn halted(&self) -> Option<String> {
        crate::accounts::halted(&self.account)
    }

    /// Halts the account: no new order passes, open entry orders are cancelled, the stops at
    /// the broker stay (a halted position stays protected). A partly filled entry is
    /// cancelled too, with its legs (they are for the whole quantity), and the filled part
    /// gets a stop of its own at the entry's stop price (7.6). One order the broker cannot
    /// cancel does not stop the rest: every failure is journalled and the halt then returns
    /// them all as one refusal.
    pub async fn halt(&self, reason: &str) -> Result<Vec<String>, Refusal> {
        crate::accounts::halt(&self.account, reason, self.at())?;
        // Only our own unfilled entries: never a leg of a bracket (cancelling one leg of an
        // OCO pair cancels its stop) and never a protective stop.
        let entries: std::collections::HashSet<String> = self
            .journal
            .entries()
            .iter()
            .filter(|e| e["kind"] == "intent" && e["strategy"] != "protect")
            .filter_map(|e| e["client_id"].as_str().map(String::from))
            .collect();
        let mut cancelled = Vec::new();
        let mut failed: Vec<String> = Vec::new();
        let mut reprotect: Vec<(String, f64)> = Vec::new();
        for o in self.broker.open_orders().await? {
            if !entries.contains(&o.client_id) || !o.side_opens() || o.filled_qty >= o.qty {
                continue;
            }
            let partial = o.filled_qty > 0.0;
            if let Err(e) = self.broker.cancel(&o.id).await {
                self.cancel_failed(&o.id, &e, &mut failed)?;
                continue;
            }
            if partial {
                for leg in o.legs.iter().filter(|l| l.open()) {
                    if let Err(e) = self.broker.cancel(&leg.id).await {
                        self.cancel_failed(&leg.id, &e, &mut failed)?;
                    }
                }
            }
            let mut entry = json!({"id": o.id, "client_id": o.client_id, "why": "halt"});
            if partial {
                entry["partial"] = json!(o.filled_qty);
                match o.legs.iter().find_map(|l| l.stop_price) {
                    Some(s) => reprotect.push((o.symbol.clone(), s)),
                    None => tracing::error!(
                        symbol = o.symbol,
                        "halt: a partly filled entry had no stop leg; the position needs one"
                    ),
                }
            }
            self.journal.write("cancel", self.at(), entry)?;
            cancelled.push(o.id);
        }
        // The filled part of each cancelled partial entry, protected at its own stop.
        if !reprotect.is_empty() {
            let positions = self.broker.positions().await?;
            for (symbol, stop) in reprotect {
                if let Some(p) = positions.iter().find(|p| p.symbol == symbol && p.qty != 0.0) {
                    self.protect(p, stop).await?;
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
            self.at(),
            json!({"id": id, "why": "halt", "error": error.to_string()}),
        )?;
        failed.push(id.to_owned());
        Ok(())
    }

    /// Lifts the halt; the user types `RESUME <account>`.
    pub fn resume(&self, typed: &str) -> Result<(), Refusal> {
        crate::accounts::resume(&self.account, typed, self.at())
    }

    // ---- live: the typed confirmation and the clock ----

    /// What the user types to start `build` live on this account.
    pub fn confirmation_text(&self, build: &str) -> String {
        format!("LIVE {} {build}", self.account.name)
    }

    /// Records the typed confirmation of a live version.
    pub fn confirm_live(&self, build: &str, typed: &str) -> Result<(), Refusal> {
        let want = self.confirmation_text(build);
        if typed.trim() != want {
            return Err(Refusal::NotConfirmed(build.into(), want));
        }
        self.journal.write("confirm_live", self.at(), json!({"build": build}))?;
        Ok(())
    }

    pub fn confirmed(&self, build: &str) -> bool {
        self.journal.entries().iter().any(|e| e["kind"] == "confirm_live" && e["build"] == build)
    }

    /// Compares the local clock with the broker's; within the tolerance it holds for an hour.
    pub async fn check_clock(&self) -> Result<i64, Refusal> {
        let t0 = self.at();
        let theirs = self.broker.clock().await?;
        let t1 = self.at();
        let ours = (t0 + t1) / 2;
        let off = ours - theirs;
        self.journal.write("clock", t1, json!({"offset_ms": off}))?;
        if off.abs() > CLOCK_TOLERANCE_MS {
            *self.clock_ok_at.lock() = None;
            return Err(Refusal::Clock(format!(
                "{off} ms from the broker's clock, the limit is {CLOCK_TOLERANCE_MS} ms"
            )));
        }
        *self.clock_ok_at.lock() = Some(t1);
        Ok(off)
    }

    fn clock_fresh(&self) -> bool {
        self.clock_ok_at.lock().is_some_and(|t| self.at() - t < CLOCK_VALID_MS)
    }

    // ---- placing ----

    fn orders_last_minute(&self) -> u32 {
        let now = self.at();
        let mut q = self.sent.lock();
        while q.front().is_some_and(|t| now - t > 60_000) {
            q.pop_front();
        }
        q.len() as u32
    }

    /// Places an intent through every guard. An order that opens or adds to a position must
    /// carry its stop, which goes to the broker with it.
    pub async fn place(&self, it: &Intent, day_pnl: f64) -> Result<Placed, Refusal> {
        use tracing::Instrument;
        let span = tracing::info_span!(
            target: "norsty::orders",
            "order.place",
            symbol = %it.symbol,
            side = ?it.side,
            qty = it.qty,
            account = %self.account.name,
            strategy = %it.strategy,
        );
        self.place_inner(it, day_pnl).instrument(span).await
    }

    async fn place_inner(&self, it: &Intent, day_pnl: f64) -> Result<Placed, Refusal> {
        if let Some(why) = self.halted() {
            self.journal.write("refused", self.at(), json!({"key": it.key, "why": "halted"}))?;
            return Err(Refusal::Halted(self.account.name.clone(), why));
        }
        if self.account.venue == Venue::Live {
            if !self.confirmed(&it.strategy) {
                return Err(Refusal::NotConfirmed(
                    it.strategy.clone(),
                    self.confirmation_text(&it.strategy),
                ));
            }
            if !self.clock_fresh() {
                return Err(Refusal::Clock("no clock check in the last hour".into()));
            }
        }
        let client_id = ids::client_id(&self.account.name, &it.strategy, &it.key);
        // Idempotence first: an intent the broker already has is never sent again.
        if let Some(o) = self.broker.by_client_id(&client_id).await? {
            self.journal.write(
                "existing",
                self.at(),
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
        if self.account.venue == Venue::Live && !reduces && !crate::LIVE_UNLOCKED {
            self.journal.write(
                "refused",
                self.at(),
                json!({"key": it.key, "client_id": client_id, "why": "live locked"}),
            )?;
            return Err(Refusal::LiveLocked);
        }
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
                self.at(),
                json!({"key": it.key, "client_id": client_id, "why": e.to_string()}),
            )?;
            return Err(e.into());
        }
        if !reduces && it.stop_loss.is_none() {
            self.journal.write(
                "refused",
                self.at(),
                json!({"key": it.key, "client_id": client_id, "why": "no stop"}),
            )?;
            return Err(Refusal::NoStop);
        }
        let req = OrderRequest {
            client_id: client_id.clone(),
            symbol: it.symbol.to_uppercase(),
            side: it.side,
            qty: it.qty,
            limit_price: it.limit_price,
            stop_price: None,
            stop_loss: if reduces { None } else { it.stop_loss },
            take_profit: if reduces { None } else { it.take_profit },
            trail_percent: None,
            class: None,
            time_in_force: None,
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
                            self.at(),
                            json!({"id": x.id, "client_id": x.client_id, "why": "the position closes"}),
                        )?;
                    }
                }
            }
        }
        // The intent is on disk before the send: a crash after this is reconciled by id.
        self.journal.write(
            "intent",
            self.at(),
            json!({"client_id": client_id, "key": it.key, "strategy": it.strategy, "order": req, "trace_id": it.trace_id, "price": it.price}),
        )?;
        self.sent.lock().push_back(self.at());
        match self.broker.submit(&req).await {
            Ok(o) => {
                self.journal.write(
                    "sent",
                    self.at(),
                    json!({"client_id": client_id, "id": o.id, "status": o.status,
                        "symbol": req.symbol, "side": req.side, "qty": req.qty, "class": o.class,
                        "stop": req.stop_loss, "strategy": it.strategy, "trace_id": it.trace_id}),
                )?;
                Ok(Placed::Sent(o))
            }
            Err(e) => {
                // A refused duplicate means the broker has it: look it up instead of failing.
                if let Ok(Some(o)) = self.broker.by_client_id(&client_id).await {
                    self.journal.write("sent", self.at(), json!({"client_id": client_id, "id": o.id, "status": o.status, "after_error": e.to_string()}))?;
                    return Ok(Placed::Existing(o));
                }
                self.journal.write(
                    "error",
                    self.at(),
                    json!({"client_id": client_id, "error": e.to_string()}),
                )?;
                Err(e.into())
            }
        }
    }

    // ---- stops at the broker ----

    /// The open stop of `symbol` whose price can be moved (a trailing stop moves itself).
    fn stop_of<'a>(orders: &'a [BrokerOrder], symbol: &str) -> Option<&'a BrokerOrder> {
        orders.iter().flat_map(|o| o.flat()).find(|o| {
            o.open()
                && o.symbol.eq_ignore_ascii_case(symbol)
                && (o.kind == "stop" || o.kind == "stop_limit")
        })
    }

    /// Moves the stop of `symbol` to `stop`, only in the position's favour (up for a long,
    /// down for a short). Returns whether it moved.
    pub async fn trail(&self, symbol: &str, stop: f64) -> Result<bool, Refusal> {
        let orders = self.broker.open_orders().await?;
        let Some(o) = Self::stop_of(&orders, symbol) else {
            return Err(Refusal::Other(format!("{symbol} has no stop at the broker")));
        };
        let cur = o.stop_price;
        // A stop without a price (never from the broker) is replaced by any price.
        let tighter = cur.is_none_or(|c| if o.side == Side::Sell { stop > c } else { stop < c });
        if !tighter {
            return Ok(false);
        }
        let r = self.broker.replace_stop(&o.id, stop).await?;
        self.journal.write(
            "trail",
            self.at(),
            json!({"symbol": symbol, "from": cur, "to": stop, "id": r.id}),
        )?;
        Ok(true)
    }

    /// Puts a stop at the broker under a position that has none.
    pub async fn protect(&self, p: &Position, stop: f64) -> Result<BrokerOrder, Refusal> {
        let side = if p.qty > 0.0 { Side::Sell } else { Side::Buy };
        let client_id = ids::client_id(
            &self.account.name,
            "protect",
            &format!("{}|{}|{stop}", p.symbol, p.qty),
        );
        if let Some(o) = self.broker.by_client_id(&client_id).await? {
            return Ok(o);
        }
        let req = OrderRequest {
            client_id: client_id.clone(),
            symbol: p.symbol.clone(),
            side,
            qty: p.qty.abs(),
            limit_price: None,
            stop_price: Some(stop),
            stop_loss: None,
            take_profit: None,
            trail_percent: None,
            class: None,
            time_in_force: None,
        };
        self.journal.write("intent", self.at(), json!({"client_id": client_id, "key": format!("protect {}", p.symbol), "strategy": "protect", "order": req}))?;
        let o = self.broker.submit(&req).await?;
        self.journal.write(
            "sent",
            self.at(),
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
                    self.journal.write("sent", self.at(), json!({"client_id": cid, "id": o.id, "status": o.status, "recovered": true}))?;
                    r.recovered.push(cid.into());
                }
                None => {
                    self.journal.write("lost", self.at(), json!({"client_id": cid}))?;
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
                    self.at(),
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
            self.at(),
            serde_json::to_value(&r).unwrap_or_default(),
        )?;
        Ok(r)
    }
}

impl BrokerOrder {
    /// Whether this order would open or add (any non-stop order; stops only protect).
    pub fn side_opens(&self) -> bool {
        !self.is_stop()
    }
}

/// Writes the halt file of an account without a broker (`norsty halt`).
pub fn halt_file(account: &AccountConf, reason: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(&account.dir)?;
    let mut f = std::fs::File::create(account.halt_file())?;
    std::io::Write::write_all(&mut f, format!("{reason}\n").as_bytes())?;
    f.sync_all()
}
