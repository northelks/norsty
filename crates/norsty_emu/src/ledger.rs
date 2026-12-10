//! The command side: checks a command against the book, appends the events it causes to
//! the log and folds them in. Fills come from quotes (`tick`): a quote younger than the
//! age limit that came at least the latency after the order, slippage on market fills, at
//! most a share of the minute's volume at once (the rest stays partially filled), day
//! orders expire at the close, a filled entry places its bracket, one side of a bracket
//! cancels the other.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use norsty_core::clock::{Clock, SharedClock};
use rust_decimal::Decimal;
use rust_decimal::prelude::FromPrimitive;
use serde::{Deserialize, Serialize};

use crate::book::{Book, Order, Status};
use crate::events::{Costs, Event, EventKind, OrderSpec, OrderType, Role, Side, Tif};
use crate::log::{EventLog, LogError};
use crate::rules::{Rules, session_open};

/// The accounts that take orders: the own emulator on live data (`venues`).
pub const EMULATED: &[&str] = &["alpaca_live_emu", "alpaca_paper_mirror"];
pub const START_CASH: f64 = 100_000.0;
/// Alpaca's intraday margin (since FINRA replaced the pattern day trader rule on
/// 2026-06-04): with this much equity a margin account gets up to 4x and shorts.
pub const MARGIN_MIN: f64 = 2000.0;
pub const INTRADAY_MULT: f64 = 4.0;

/// Why an order was refused.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Refused {
    #[error("{0}")]
    Rule(String),
    #[error("{0}")]
    Log(String),
}

impl From<LogError> for Refused {
    fn from(e: LogError) -> Self {
        Self::Log(e.to_string())
    }
}

fn no(msg: impl Into<String>) -> Refused {
    Refused::Rule(msg.into())
}

/// A quote for a fill: bid, ask, last trade, the minute's volume and range, its time,
/// where it came from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Quote {
    pub bid: f64,
    pub ask: f64,
    pub last: f64,
    /// Epoch milliseconds.
    pub t_ms: i64,
    #[serde(default)]
    pub volume: Option<f64>,
    #[serde(default)]
    pub range: Option<f64>,
    /// `alpaca`, `bars` (a replay of minute bars) ...
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub feed: Option<String>,
}

/// How a tick fills: at what moment, how old a quote may be, what a fill costs.
pub struct TickWith<'a> {
    pub now_ms: i64,
    /// Overrides the rules' quote age (a replay of bars uses two minutes).
    pub max_age_s: Option<f64>,
    /// The fees of a fill of `qty` at `price` at epoch second `t`.
    pub fees: &'a dyn Fn(&Order, f64, f64, i64) -> Costs,
    /// Only orders of these venues (all when empty).
    pub venues: &'a [&'a str],
}

impl std::fmt::Debug for TickWith<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TickWith")
            .field("now_ms", &self.now_ms)
            .field("max_age_s", &self.max_age_s)
            .field("venues", &self.venues)
            .finish_non_exhaustive()
    }
}

/// The ledger.
#[derive(Debug)]
pub struct Ledger {
    log: EventLog,
    book: Book,
    clock: SharedClock,
    pub rules: Rules,
}

fn day_end_ms(created_ms: i64, extended: bool) -> i64 {
    // A day order lives until the close of its session: the day it was placed, or the next
    // weekday when it was placed after the close or on a weekend.
    let end = if extended { 20 * 60 } else { 16 * 60 };
    let c = norsty_core::time::zoned(created_ms.div_euclid(1000));
    let mut day = c.date();
    let wd = |d: jiff::civil::Date| d.weekday().to_monday_one_offset();
    if i32::from(c.hour()) * 60 + i32::from(c.minute()) >= end || wd(day) >= 6 {
        day = day.tomorrow().unwrap_or(day);
        while wd(day) >= 6 {
            day = day.tomorrow().unwrap_or(day);
        }
    }
    norsty_core::time::ny_at(day, (end / 60) as i8, (end % 60) as i8) * 1000
}

impl Ledger {
    /// Opens (or creates) the log at `path` and folds it.
    pub fn open(path: &Path, clock: SharedClock) -> Result<Self, Refused> {
        let log = EventLog::open(path)?;
        let book = Book::replay(&log.read(None)?);
        Ok(Self { log, book, clock, rules: Rules::default() })
    }

    /// A ledger over a log in memory (the simulation).
    pub fn in_memory(clock: SharedClock) -> Result<Self, Refused> {
        Ok(Self {
            log: EventLog::in_memory()?,
            book: Book::default(),
            clock,
            rules: Rules::default(),
        })
    }

    /// Every event so far.
    pub fn events(&self) -> Result<Vec<Event>, Refused> {
        Ok(self.log.read(None)?)
    }

    pub fn book(&self) -> &Book {
        &self.book
    }

    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    /// The book as it was at `until_ms` (the player, the audit).
    pub fn replay(&self, until_ms: i64) -> Result<Book, Refused> {
        Ok(Book::replay(&self.log.read(Some(until_ms))?))
    }

    /// Every event (or the last `limit`).
    pub fn history(&self, limit: usize) -> Result<Vec<Event>, Refused> {
        let all = self.log.read(None)?;
        let k = all.len().saturating_sub(limit);
        Ok(all[k..].to_vec())
    }

    /// The events of one symbol on one account, oldest first.
    pub fn story(&self, venue: &str, symbol: &str) -> Result<Vec<Event>, Refused> {
        let book = &self.book;
        Ok(self
            .log
            .read(None)?
            .into_iter()
            .filter(|e| match &e.kind {
                EventKind::Placed { spec, .. } => spec.venue == venue && spec.symbol == symbol,
                EventKind::Filled { id, .. }
                | EventKind::Canceled { id, .. }
                | EventKind::Triggered { id, .. }
                | EventKind::Expired { id }
                | EventKind::StopMoved { id, .. } => book
                    .orders
                    .get(id)
                    .is_some_and(|o| o.spec.venue == venue && o.spec.symbol == symbol),
                EventKind::Dividend { venue: v, symbol: s, .. }
                | EventKind::Manager { venue: v, symbol: s, .. } => v == venue && s == symbol,
                EventKind::Split { symbol: s, .. } => s == symbol,
                EventKind::CashSet { .. } => false,
            })
            .collect())
    }

    fn append(&mut self, kinds: Vec<EventKind>) -> Result<Vec<Event>, Refused> {
        if kinds.is_empty() {
            return Ok(Vec::new());
        }
        // The log's times only go forward (a replay of bars appends at the clock's now).
        let t = self.clock.now_ms().max(self.book.at_ms);
        let evs = self.log.append(t, kinds)?;
        for e in &evs {
            self.book.apply(e);
        }
        Ok(evs)
    }

    fn ensure_cash(&mut self, venue: &str) -> Result<(), Refused> {
        if !self.book.start_cash.contains_key(venue) {
            self.append(vec![EventKind::CashSet {
                venue: venue.into(),
                cash: Decimal::from_f64(START_CASH).unwrap_or_default(),
            }])?;
        }
        Ok(())
    }

    /// Sets an account's start cash (a reset keeps the history, the cash moves by the
    /// difference).
    pub fn set_cash(&mut self, venue: &str, cash: f64) -> Result<(), Refused> {
        if !EMULATED.contains(&venue) {
            return Err(no(format!("{venue} is not an emulated account")));
        }
        self.append(vec![EventKind::CashSet {
            venue: venue.into(),
            cash: Decimal::from_f64(cash).unwrap_or_default().round_dp(2),
        }])?;
        Ok(())
    }

    /// What a new entry may still spend: up to 4x equity on a margin account with $2,000
    /// or more, else 1x, less the positions at cost and the working entry orders.
    pub fn buying_power(&self, venue: &str, marks: &BTreeMap<String, f64>) -> f64 {
        let eq = self.book.equity(venue, marks);
        let mult = if eq >= MARGIN_MIN { INTRADAY_MULT } else { 1.0 };
        let gross: f64 = self.book.open_positions(venue).map(|p| p.qty.abs() * p.avg()).sum();
        let held: f64 = self
            .book
            .open_orders(venue)
            .filter(|o| o.spec.role == Role::Entry)
            .map(|o| {
                let px = o
                    .spec
                    .limit_price
                    .or(o.spec.stop_price)
                    .or_else(|| marks.get(&o.spec.symbol).copied())
                    .unwrap_or(0.0);
                o.remaining() * px
            })
            .sum();
        ((mult * eq - gross - held) * 100.0).round() / 100.0
    }

    fn next_id(&self) -> String {
        format!("o{:06}", self.book.order_seq.len() + 1)
    }

    /// Places an order after the checks every order passes (venue, quantity, prices); the
    /// account's own rules are the caller's (`emulator`).
    pub fn place(&mut self, mut spec: OrderSpec) -> Result<Order, Refused> {
        Self::shape(&mut spec)?;
        self.ensure_cash(&spec.venue)?;
        let id = self.next_id();
        self.append(vec![EventKind::Placed { id: id.clone(), spec }])?;
        Ok(self.book.orders[&id].clone())
    }

    fn shape(spec: &mut OrderSpec) -> Result<(), Refused> {
        if !EMULATED.contains(&spec.venue.as_str()) {
            return Err(no(format!("{} is not an emulated account", spec.venue)));
        }
        spec.symbol = spec.symbol.trim().to_ascii_uppercase();
        if spec.qty.is_nan() || spec.qty <= 0.0 || !spec.qty.is_finite() {
            return Err(no("qty must be positive"));
        }
        if matches!(spec.kind, OrderType::Limit | OrderType::StopLimit)
            && spec.limit_price.is_none_or(|p| p <= 0.0)
        {
            return Err(no(format!("a {} order needs a limit price", spec.kind.as_str())));
        }
        if matches!(spec.kind, OrderType::Stop | OrderType::StopLimit)
            && spec.stop_price.is_none_or(|p| p <= 0.0)
        {
            return Err(no(format!("a {} order needs a stop price", spec.kind.as_str())));
        }
        if spec.symbol.contains('/') {
            return Err(no("currency pairs are not traded at Alpaca: US stocks only"));
        }
        Ok(())
    }

    /// Places an order with the simple account rules (the simulation); `price` is the
    /// latest price for the buying-power check of a market order.
    pub fn submit(&mut self, mut spec: OrderSpec, price: Option<f64>) -> Result<Order, Refused> {
        Self::shape(&mut spec)?;
        if spec.extended && spec.kind != OrderType::Limit {
            return Err(no("extended hours take limit orders only"));
        }
        self.ensure_cash(&spec.venue)?;
        if spec.role == Role::Entry {
            let held = self.book.position_qty(&spec.venue, &spec.symbol);
            let marks: BTreeMap<String, f64> =
                price.map(|p| (spec.symbol.clone(), p)).into_iter().collect();
            let opening_short = spec.side == Side::Sell && held <= 0.0;
            let eq = self.book.equity(&spec.venue, &marks);
            if opening_short && eq < MARGIN_MIN {
                return Err(no(format!(
                    "shorts need a margin account with ${MARGIN_MIN:.0} of equity"
                )));
            }
            let reduces =
                (spec.side == Side::Sell && held > 0.0) || (spec.side == Side::Buy && held < 0.0);
            if !reduces {
                let px = spec.limit_price.or(spec.stop_price).or(price).unwrap_or(0.0);
                let bp = self.buying_power(&spec.venue, &marks);
                if spec.qty * px > bp + 1e-6 {
                    return Err(no(format!(
                        "not enough buying power: needs ${:.2}, has ${bp:.2}",
                        spec.qty * px
                    )));
                }
            }
        }
        self.place(spec)
    }

    /// Cancels an open order.
    pub fn cancel(&mut self, id: &str, reason: &str) -> Result<(), Refused> {
        match self.book.orders.get(id) {
            None => Err(no(format!("no order {id}"))),
            Some(o) if !o.status.is_open() => {
                Err(no(format!("order {id} is {:?}", o.status).to_lowercase()))
            }
            Some(_) => {
                self.append(vec![EventKind::Canceled { id: id.into(), reason: reason.into() }])?;
                Ok(())
            }
        }
    }

    /// Moves an open stop order's price.
    pub fn move_stop(&mut self, id: &str, stop: f64) -> Result<(), Refused> {
        match self.book.orders.get(id) {
            None => Err(no(format!("no order {id}"))),
            Some(o) if !o.status.is_open() => {
                Err(no(format!("order {id} is {:?}", o.status).to_lowercase()))
            }
            Some(o) if !matches!(o.spec.kind, OrderType::Stop | OrderType::StopLimit) => {
                Err(no(format!("order {id} is not a stop order")))
            }
            Some(_) if !(stop.is_finite() && stop > 0.0) => Err(no("the stop must be positive")),
            Some(_) => {
                self.append(vec![EventKind::StopMoved { id: id.into(), stop }])?;
                Ok(())
            }
        }
    }

    /// Closes a position at market.
    pub fn close(
        &mut self,
        venue: &str,
        symbol: &str,
        by: &str,
        price: Option<f64>,
    ) -> Result<Option<Order>, Refused> {
        let Some((side, qty)) = self.book.closing_side(venue, symbol) else { return Ok(None) };
        // The guards go first.
        let guards: Vec<String> = self
            .book
            .open_orders(venue)
            .filter(|o| o.spec.symbol == symbol)
            .map(|o| o.id.clone())
            .collect();
        for g in guards {
            self.cancel(&g, "the position is closed")?;
        }
        let spec = OrderSpec {
            venue: venue.into(),
            symbol: symbol.into(),
            side,
            qty,
            kind: OrderType::Market,
            limit_price: None,
            stop_price: None,
            tif: Tif::Day,
            extended: false,
            take_profit: None,
            stop_loss: None,
            created_by: by.into(),
            managed_by: by.into(),
            strategy: String::new(),
            reason: "close".into(),
            parent_id: None,
            role: Role::Entry,
            oco: None,
            client_id: String::new(),
        };
        self.submit(spec, price).map(Some)
    }

    fn fill_price(&self, o: &Order, q: &Quote, slip: f64) -> Option<f64> {
        let buy = o.spec.side == Side::Buy;
        // A missing side of the quote (0) reads as the last trade: never a fill at zero,
        // never a sell stop hit by an empty bid.
        let last = q.last;
        let near = |x: f64| if x > 0.0 { x } else { last };
        let (bid, ask) = (near(q.bid), near(q.ask));
        if !(bid > 0.0 && ask > 0.0) {
            return None;
        }
        let stopish = matches!(o.spec.kind, OrderType::Stop | OrderType::StopLimit);
        if stopish && o.status != Status::Triggered {
            let stop = o.spec.stop_price?;
            let hit = if buy { ask.max(last) >= stop } else { bid.min(last) <= stop };
            if !hit {
                return None;
            }
            if o.spec.kind == OrderType::Stop {
                return Some(if buy {
                    stop.max(ask) * (1.0 + slip)
                } else {
                    stop.min(bid) * (1.0 - slip)
                });
            }
            return Some(-1.0);
        }
        if o.spec.kind == OrderType::Market
            || (o.spec.kind == OrderType::Stop && o.status == Status::Triggered)
        {
            return Some(if buy { ask * (1.0 + slip) } else { bid * (1.0 - slip) });
        }
        let lim = o.spec.limit_price?;
        let touch = self.rules.limit_fill == "touch";
        if buy && (if touch { ask <= lim } else { ask < lim || last < lim }) {
            return Some(lim.min(ask));
        }
        if !buy && (if touch { bid >= lim } else { bid > lim || last > lim }) {
            return Some(lim.max(bid));
        }
        None
    }

    /// Fills, triggers and expires open orders against `quotes` at the clock's moment with
    /// Alpaca's default fees; returns the fill events.
    pub fn tick(&mut self, quotes: &BTreeMap<String, Quote>) -> Result<Vec<Event>, Refused> {
        let fees =
            |o: &Order, qty: f64, px: f64, t: i64| crate::costs::alpaca(o.spec.side, qty, px, t);
        let now_ms = self.clock.now_ms();
        self.tick_with(quotes, &TickWith { now_ms, max_age_s: None, fees: &fees, venues: &[] })
    }

    /// [`Self::tick`] at a given moment with given fees (the live loop, a replay of bars).
    pub fn tick_with(
        &mut self,
        quotes: &BTreeMap<String, Quote>,
        w: &TickWith<'_>,
    ) -> Result<Vec<Event>, Refused> {
        let now = w.now_ms;
        let max_age = w.max_age_s.unwrap_or(self.rules.max_age_s);
        let mut out = Vec::new();
        let open: Vec<Order> = self
            .book
            .open_orders("")
            .filter(|o| w.venues.is_empty() || w.venues.contains(&o.spec.venue.as_str()))
            .cloned()
            .collect();
        for o in open {
            // An order the bracket's other side already canceled in this tick.
            if !self.book.orders.get(&o.id).is_some_and(|x| x.status.is_open()) {
                continue;
            }
            if o.spec.tif == Tif::Day && now >= day_end_ms(o.created_ms, o.spec.extended) {
                self.append(vec![EventKind::Expired { id: o.id.clone() }])?;
                continue;
            }
            let Some(q) = quotes.get(&o.spec.symbol) else { continue };
            let late = q.t_ms < o.created_ms + self.rules.latency_ms;
            if (now - q.t_ms) as f64 > max_age * 1000.0 || late {
                continue;
            }
            if !session_open(q.t_ms.div_euclid(1000), o.spec.extended) {
                continue;
            }
            let parts = self.rules.slip(
                q.bid,
                q.ask,
                q.last,
                q.range.unwrap_or(0.0),
                q.t_ms.div_euclid(1000),
                o.spec.extended,
            );
            let slip = parts.total;
            let Some(px) = self.fill_price(&o, q, slip) else {
                if o.spec.tif == Tif::Ioc {
                    self.append(vec![EventKind::Canceled {
                        id: o.id.clone(),
                        reason: "immediate or cancel: no fill now".into(),
                    }])?;
                }
                continue;
            };
            if px < 0.0 {
                self.append(vec![EventKind::Triggered { id: o.id.clone(), price: q.last }])?;
                continue;
            }
            let px = (px * 1e4).round() / 1e4;
            let want = o.remaining();
            let mut part = want;
            if let Some(vol) = q.volume.filter(|v| *v > 0.0) {
                part = want.min(self.rules.max_participation * vol);
                if want >= 1.0 {
                    part = part.floor();
                }
                if part <= 0.0 {
                    continue;
                }
            }
            let costs = (w.fees)(&o, part, px, q.t_ms.div_euclid(1000));
            let vol = q.volume.unwrap_or(0.0);
            let quote = serde_json::json!({
                "bid": q.bid, "ask": q.ask, "last": q.last, "t": q.t_ms as f64 / 1000.0,
                "source": q.source.as_deref().unwrap_or("alpaca"),
                "feed": q.feed.as_deref().unwrap_or("iex"),
                "age_s": ((now - q.t_ms) as f64).round() / 1000.0,
                "latency_ms": q.t_ms - o.created_ms,
                "participation": if vol > 0.0 { Some((part / vol * 1e4).round() / 1e4) } else { None },
                "slippage_bps": parts,
                "slip_bps": slip * 1e4,
            });
            let evs = self.append(vec![EventKind::Filled {
                id: o.id.clone(),
                qty: part,
                price: px,
                costs,
                quote: Some(quote),
            }])?;
            out.extend(evs);
            let done = self.book.orders.get(&o.id).is_some_and(|x| x.status == Status::Filled);
            if !done {
                continue;
            }
            if let Some(group) = &o.spec.oco {
                let others: Vec<String> = self
                    .book
                    .open_orders("")
                    .filter(|x| x.spec.oco.as_ref() == Some(group) && x.id != o.id)
                    .map(|x| x.id.clone())
                    .collect();
                for other in others {
                    self.append(vec![EventKind::Canceled {
                        id: other,
                        reason: "the other side of the bracket filled".into(),
                    }])?;
                }
            }
            if o.spec.role == Role::Entry
                && (o.spec.take_profit.is_some() || o.spec.stop_loss.is_some())
            {
                self.bracket(&o)?;
            }
        }
        Ok(out)
    }

    fn bracket(&mut self, o: &Order) -> Result<(), Refused> {
        let group = format!("g{}", o.id);
        let base = OrderSpec {
            venue: o.spec.venue.clone(),
            symbol: o.spec.symbol.clone(),
            side: o.spec.side.other(),
            qty: o.spec.qty,
            kind: OrderType::Limit,
            limit_price: None,
            stop_price: None,
            tif: Tif::Gtc,
            extended: false,
            take_profit: None,
            stop_loss: None,
            created_by: o.spec.created_by.clone(),
            managed_by: o.spec.managed_by.clone(),
            strategy: o.spec.strategy.clone(),
            reason: String::new(),
            parent_id: Some(o.id.clone()),
            role: Role::Tp,
            oco: Some(group),
            client_id: String::new(),
        };
        if let Some(tp) = o.spec.take_profit {
            self.place(OrderSpec { limit_price: Some(tp), ..base.clone() })?;
        }
        if let Some(sl) = o.spec.stop_loss {
            self.place(OrderSpec {
                kind: OrderType::Stop,
                stop_price: Some(sl),
                role: Role::Sl,
                ..base
            })?;
        }
        Ok(())
    }

    /// A cash dividend: every account holding the symbol over the close before the
    /// ex-date gets `per_share` for each share.
    pub fn dividend(&mut self, symbol: &str, per_share: f64) -> Result<Vec<Event>, Refused> {
        let held: Vec<(String, f64)> = self
            .book
            .positions
            .values()
            .filter(|p| p.symbol == symbol && p.qty != 0.0)
            .map(|p| (p.venue.clone(), p.qty))
            .collect();
        let kinds = held
            .into_iter()
            .map(|(venue, qty)| EventKind::Dividend {
                venue,
                symbol: symbol.into(),
                per_share,
                qty,
                amount: Decimal::from_f64(qty * per_share).unwrap_or_default().round_dp(2),
            })
            .collect();
        self.append(kinds)
    }

    /// A split: `ratio` new shares for one.
    pub fn split(&mut self, symbol: &str, ratio: f64) -> Result<(), Refused> {
        if ratio.is_nan() || ratio <= 0.0 {
            return Err(no("a split ratio is positive"));
        }
        self.append(vec![EventKind::Split { symbol: symbol.into(), ratio }])?;
        Ok(())
    }

    /// Who manages a position (an agent's name).
    pub fn set_manager(&mut self, venue: &str, symbol: &str, agent: &str) -> Result<(), Refused> {
        self.append(vec![EventKind::Manager {
            venue: venue.into(),
            symbol: symbol.into(),
            agent: agent.into(),
        }])?;
        Ok(())
    }
}

/// A market order spec for tests and tools.
pub fn market(venue: &str, symbol: &str, side: Side, qty: f64, by: &str) -> OrderSpec {
    OrderSpec {
        venue: venue.into(),
        symbol: symbol.into(),
        side,
        qty,
        kind: OrderType::Market,
        limit_price: None,
        stop_price: None,
        tif: Tif::Day,
        extended: false,
        take_profit: None,
        stop_loss: None,
        created_by: by.into(),
        managed_by: by.into(),
        strategy: String::new(),
        reason: String::new(),
        parent_id: None,
        role: Role::Entry,
        oco: None,
        client_id: String::new(),
    }
}
