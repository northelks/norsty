//! The emulated accounts as the terminal sees them: the ledger with each broker's account
//! rules (margin or cash, intraday buying power, shorts, settled cash, the account's own
//! limits), costs, splits and dividends from the store, and the views the app and the
//! agents read (orders, positions, the story of a symbol, balances) as JSON.
//!
//! Splits and dividends are read from the store at read time, as before: a fill keeps
//! the shares it bought, and today's units are its shares times the splits since; a
//! dividend is the shares held over its ex-date times its amount.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::book::{Fill, Order, Status};
use crate::costs::{self, round2};
use crate::events::{Costs, Event, EventKind, OrderSpec, OrderType, Role, Side, Tif};
use crate::fmt::{g, pct1, thousands};
use crate::ledger::{INTRADAY_MULT, Ledger, MARGIN_MIN, Quote, Refused, START_CASH, TickWith};
use crate::venues;

/// Splits and cash dividends of a symbol (the store; nothing in tests unless given).
pub trait Actions: Send + Sync {
    /// `(ex-time epoch seconds, ratio)`, oldest first.
    fn splits(&self, symbol: &str) -> Vec<(f64, f64)>;
    /// `(ex-time epoch seconds, amount per share in today's units)`, oldest first.
    fn dividends(&self, symbol: &str) -> Vec<(f64, f64)>;
}

/// No corporate actions.
#[derive(Debug, Default)]
pub struct NoActions;

impl Actions for NoActions {
    fn splits(&self, _: &str) -> Vec<(f64, f64)> {
        Vec::new()
    }
    fn dividends(&self, _: &str) -> Vec<(f64, f64)> {
        Vec::new()
    }
}

/// An order as the API takes it (`POST /emu/{venue}/orders`).
#[derive(Debug, Clone, Deserialize)]
pub struct OrderIn {
    pub symbol: String,
    pub side: String,
    pub qty: f64,
    #[serde(default = "market", rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub limit_price: Option<f64>,
    #[serde(default)]
    pub stop_price: Option<f64>,
    #[serde(default = "day")]
    pub tif: String,
    #[serde(default)]
    pub extended: bool,
    #[serde(default)]
    pub take_profit: Option<f64>,
    #[serde(default)]
    pub stop_loss: Option<f64>,
    #[serde(default = "user")]
    pub created_by: String,
    #[serde(default)]
    pub managed_by: Option<String>,
    #[serde(default)]
    pub strategy: String,
    #[serde(default)]
    pub reason: String,
    /// `entry` from outside; `tp`, `sl`, `exit` from the ledger itself.
    #[serde(default = "entry")]
    pub role: String,
    /// The order path's idempotent id; a repeated one is refused, as at Alpaca.
    #[serde(default)]
    pub client_id: String,
}

fn market() -> String {
    "market".into()
}
fn day() -> String {
    "day".into()
}
fn user() -> String {
    "user".into()
}
fn entry() -> String {
    "entry".into()
}

impl OrderIn {
    /// A market order (agents, strategies, tests).
    pub fn market(symbol: &str, side: &str, qty: f64, by: &str) -> Self {
        Self {
            symbol: symbol.into(),
            side: side.into(),
            qty,
            kind: market(),
            limit_price: None,
            stop_price: None,
            tif: day(),
            extended: false,
            take_profit: None,
            stop_loss: None,
            created_by: by.into(),
            managed_by: None,
            strategy: String::new(),
            reason: String::new(),
            role: entry(),
            client_id: String::new(),
        }
    }

    /// The limits of the form: lengths and positive prices.
    pub fn validate(&self) -> Result<(), String> {
        let n = self.symbol.trim().chars().count();
        if n == 0 || n > 10 {
            return Err("symbol: 1 to 10 characters".into());
        }
        if self.qty.is_nan() || self.qty <= 0.0 {
            return Err("qty must be positive".into());
        }
        for (k, v) in [
            ("limit_price", self.limit_price),
            ("stop_price", self.stop_price),
            ("take_profit", self.take_profit),
            ("stop_loss", self.stop_loss),
        ] {
            if v.is_some_and(|x| x.is_nan() || x <= 0.0) {
                return Err(format!("{k} must be positive"));
            }
        }
        for (k, v, most) in [
            ("created_by", &self.created_by, 120),
            ("strategy", &self.strategy, 120),
            ("reason", &self.reason, 500),
        ] {
            if v.chars().count() > most {
                return Err(format!("{k}: at most {most} characters"));
            }
        }
        if self.managed_by.as_ref().is_some_and(|m| m.chars().count() > 120) {
            return Err("managed_by: at most 120 characters".into());
        }
        Ok(())
    }
}

/// How far past the touch a closing limit may fill: 5 basis points.
pub const CLOSE_REACH: f64 = 0.0005;

/// The limit that closes now: the bid to sell, the ask to buy (the last price when a
/// side is missing), [`CLOSE_REACH`] beyond it and rounded away from the market, so it
/// fills at the touch now and never further than that from it.
pub fn closing_limit(side: Side, q: Option<&Quote>) -> Option<f64> {
    let q = q?;
    let near = if side == Side::Sell { q.bid } else { q.ask };
    let mut px = if near > 0.0 { near } else { q.last };
    if px.is_nan() || px <= 0.0 {
        return None;
    }
    px *= if side == Side::Sell { 1.0 - CLOSE_REACH } else { 1.0 + CLOSE_REACH };
    let tick = if px >= 1.0 { 0.01 } else { 0.0001 };
    let steps = px / tick;
    let n = if side == Side::Sell { (steps + 1e-9).floor() } else { (steps - 1e-9).ceil() };
    Some((n * tick * 1e6).round() / 1e6)
}

/// A filled order (or one fill of it) as the positions and cash read it.
#[derive(Debug, Clone)]
struct FillRow {
    symbol: String,
    side: Side,
    qty: f64,
    price: f64,
    at: f64,
    fee: f64,
    order: String,
    created_by: String,
    managed_by: String,
    strategy: String,
}

/// The New York day of an epoch second.
fn ny_day(t: f64) -> String {
    norsty_core::time::ny_date(t.floor() as i64).to_string()
}

fn side_of(s: &str) -> Result<Side, Refused> {
    match s {
        "buy" => Ok(Side::Buy),
        "sell" => Ok(Side::Sell),
        _ => Err(Refused::Rule("side: buy or sell".into())),
    }
}

fn no(msg: impl Into<String>) -> Refused {
    Refused::Rule(msg.into())
}

/// The emulated accounts.
pub struct Emulator {
    pub led: Ledger,
    data: PathBuf,
    actions: Arc<dyn Actions>,
}

impl std::fmt::Debug for Emulator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Emulator").field("data", &self.data).finish_non_exhaustive()
    }
}

impl Emulator {
    /// Over the ledger `led`, with the files of `data/emu` and the store's actions.
    pub fn new(mut led: Ledger, data: &Path, actions: Arc<dyn Actions>) -> Self {
        led.rules = crate::rules::Rules::load(data);
        Self { led, data: data.to_path_buf(), actions }
    }

    fn now(&self) -> f64 {
        self.led.clock().now_ms() as f64 / 1000.0
    }

    // D3: the small files (`accounts.json`, `managers.json`, `borrow.json`) are documents
    // in `data/state.db` under their old paths `emu/<name>`.
    fn read_json(&self, name: &str) -> Map<String, Value> {
        match norsty_core::state::doc(&self.data, &format!("emu/{name}")) {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        }
    }

    fn write_json(&self, name: &str, v: &Map<String, Value>) -> Result<(), Refused> {
        norsty_core::state::put_doc(&self.data, &format!("emu/{name}"), &Value::Object(v.clone()))
            .map_err(Refused::Log)
    }

    // ------------------------------------------------------------------ accounts

    /// The start cash: the ledger's, else the old `accounts.json`, else the default.
    pub fn start_cash(&self, venue: &str) -> f64 {
        use rust_decimal::prelude::ToPrimitive;
        if let Some(c) = self.led.book().start_cash.get(venue) {
            return c.to_f64().unwrap_or(START_CASH);
        }
        self.read_json("accounts.json")
            .get(venue)
            .and_then(|a| a.get("cash"))
            .and_then(Value::as_f64)
            .unwrap_or(START_CASH)
    }

    /// The account's settings: start cash and `type` (margin or cash), the limits.
    pub fn account(&self, venue: &str) -> Map<String, Value> {
        let mut a = self
            .read_json("accounts.json")
            .get(venue)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        a.remove("pdt"); // the pattern day trader rule is gone since 2026-06-04
        let mut out = Map::new();
        out.insert("cash".into(), json!(self.start_cash(venue)));
        out.insert("type".into(), json!("margin"));
        for (k, v) in a {
            if k != "cash" {
                out.insert(k, v);
            }
        }
        out
    }

    /// Changes account settings (`type`, `tariff`, `currency`, `resident`, the limits;
    /// `cash` is the start cash).
    pub fn set_account(
        &mut self,
        venue: &str,
        mut values: Map<String, Value>,
    ) -> Result<(), Refused> {
        if let Some(c) = values.remove("cash").and_then(|v| v.as_f64()) {
            self.set_start_cash(venue, c)?;
        }
        let mut all = self.read_json("accounts.json");
        let entry = all.entry(venue.to_string()).or_insert_with(|| json!({}));
        if let Some(o) = entry.as_object_mut() {
            o.extend(values);
        }
        self.write_json("accounts.json", &all)
    }

    /// Sets the start cash (a reset keeps the history; the cash moves by the difference).
    pub fn set_start_cash(&mut self, venue: &str, cash: f64) -> Result<(), Refused> {
        self.led.set_cash(venue, cash)?;
        let mut all = self.read_json("accounts.json");
        let entry = all.entry(venue.to_string()).or_insert_with(|| json!({}));
        if let Some(o) = entry.as_object_mut() {
            o.insert("cash".into(), json!(cash));
        }
        self.write_json("accounts.json", &all)
    }

    fn broker(venue: &str) -> &'static str {
        venues::by_id(venue).map_or("Alpaca", |v| v.broker)
    }

    /// The fees of a fill on `venue`.
    pub fn fees(&self, venue: &str, side: Side, qty: f64, px: f64, t: i64) -> Costs {
        let acc = self.account(venue);
        costs::order_costs(&self.data, Self::broker(venue), side, qty, px, t, Some(&acc))
            .unwrap_or_else(|_| costs::alpaca(side, qty, px, t))
    }

    // ------------------------------------------------------------------ rows

    fn split_factor(&self, symbol: &str, t: f64, now: f64) -> f64 {
        self.actions
            .splits(symbol)
            .iter()
            .filter(|(ex, _)| t < *ex && *ex <= now)
            .map(|(_, r)| r)
            .product()
    }

    fn detail(q: Option<&Value>) -> Value {
        let Some(q) = q else { return Value::Null };
        json!({
            "quote": {"bid": q["bid"], "ask": q["ask"], "last": q["last"], "t": q["t"]},
            "source": q["source"], "feed": q["feed"], "age_s": q["age_s"],
            "latency_ms": q["latency_ms"], "participation": q["participation"],
            "slippage_bps": q["slippage_bps"],
        })
    }

    fn costs_json(f: &Fill) -> Value {
        let mut c = serde_json::to_value(&f.costs).unwrap_or(Value::Null);
        if let Some(o) = c.as_object_mut()
            && f.quote.is_some()
        {
            o.insert("fill".into(), Self::detail(f.quote.as_ref()));
        }
        c
    }

    fn base_row(o: &Order) -> Map<String, Value> {
        let s = &o.spec;
        let mut m = Map::new();
        m.insert("id".into(), json!(o.id));
        m.insert("venue".into(), json!(s.venue));
        m.insert("symbol".into(), json!(s.symbol));
        m.insert("side".into(), json!(s.side.as_str()));
        m.insert("qty".into(), json!(s.qty));
        m.insert("type".into(), json!(s.kind.as_str()));
        m.insert("limit_price".into(), json!(s.limit_price));
        m.insert("stop_price".into(), json!(s.stop_price));
        m.insert("tif".into(), json!(s.tif.as_str()));
        m.insert("extended".into(), json!(s.extended));
        m.insert("status".into(), json!(o.status));
        m.insert("created_at".into(), json!(o.created_ms as f64 / 1000.0));
        m.insert("filled_at".into(), Value::Null);
        m.insert("fill_price".into(), Value::Null);
        m.insert("costs".into(), Value::Null);
        m.insert("created_by".into(), json!(s.created_by));
        m.insert("managed_by".into(), json!(s.managed_by));
        m.insert("strategy".into(), json!(s.strategy));
        m.insert("reason".into(), json!(s.reason));
        m.insert("parent_id".into(), json!(s.parent_id));
        m.insert("role".into(), json!(s.role.as_str()));
        m.insert("oco".into(), json!(s.oco));
        m.insert("take_profit".into(), json!(s.take_profit));
        m.insert("stop_loss".into(), json!(s.stop_loss));
        m
    }

    /// An order as rows: a part filled before the rest is a filled child order of its
    /// own (`<id>.<n>`, the parent's id in `parent_id`), the order keeps what is left.
    fn order_rows(o: &Order) -> Vec<Map<String, Value>> {
        let n = o.fills.len();
        let done = o.status == Status::Filled && n > 0;
        let kids = if done { n - 1 } else { n };
        let mut out = Vec::with_capacity(kids + 1);
        let mut kid_qty = 0.0;
        for (i, f) in o.fills.iter().take(kids).enumerate() {
            let mut r = Self::base_row(o);
            r.insert("id".into(), json!(format!("{}.{}", o.id, i + 1)));
            r.insert("qty".into(), json!(f.qty));
            r.insert("status".into(), json!("filled"));
            r.insert("filled_at".into(), json!(f.at()));
            r.insert("fill_price".into(), json!(f.price));
            r.insert("costs".into(), Self::costs_json(f));
            r.insert("parent_id".into(), json!(o.id));
            r.insert("oco".into(), Value::Null);
            r.insert("take_profit".into(), Value::Null);
            r.insert("stop_loss".into(), Value::Null);
            kid_qty += f.qty;
            out.push(r);
        }
        let mut r = Self::base_row(o);
        r.insert("qty".into(), json!(o.spec.qty - kid_qty));
        if done && let Some(f) = o.fills.last() {
            r.insert("filled_at".into(), json!(f.at()));
            r.insert("fill_price".into(), json!(f.price));
            r.insert("costs".into(), Self::costs_json(f));
        }
        out.push(r);
        out
    }

    /// Every order of `venue` (all when `None`) as rows, in placing order.
    fn rows(&self, venue: Option<&str>) -> Vec<Map<String, Value>> {
        let b = self.led.book();
        b.order_seq
            .iter()
            .filter_map(|id| b.orders.get(id))
            .filter(|o| venue.is_none_or(|v| o.spec.venue == v))
            .flat_map(Self::order_rows)
            .collect()
    }

    /// Orders, newest first: `status` is `open`, `all` or one status.
    pub fn orders(&self, venue: Option<&str>, status: &str, limit: usize) -> Vec<Value> {
        let open = ["new", "accepted", "triggered", "partially_filled"];
        let mut rows: Vec<Map<String, Value>> = self
            .rows(venue)
            .into_iter()
            .filter(|r| {
                let s = r["status"].as_str().unwrap_or("");
                match status {
                    "open" => open.contains(&s),
                    "all" => true,
                    x => s == x,
                }
            })
            .collect();
        rows.reverse();
        rows.sort_by(|a, b| {
            let t = |r: &Map<String, Value>| r["created_at"].as_f64().unwrap_or(0.0);
            t(b).total_cmp(&t(a))
        });
        rows.into_iter().take(limit).map(Value::Object).collect()
    }

    /// One order as a row.
    pub fn order(&self, id: &str) -> Result<Value, Refused> {
        let o = self.led.book().orders.get(id).ok_or_else(|| no("no such order"))?;
        Ok(Value::Object(Self::order_rows(o).pop().unwrap_or_default()))
    }

    /// Filled orders, newest first (the account's transactions).
    pub fn history(&self, venue: Option<&str>, limit: usize) -> Vec<Value> {
        self.orders(venue, "filled", limit)
    }

    /// Every fill of `venue`, oldest first.
    fn fills(&self, venue: &str) -> Vec<FillRow> {
        let b = self.led.book();
        let mut out: Vec<FillRow> = b
            .orders
            .values()
            .filter(|o| o.spec.venue == venue)
            .flat_map(|o| {
                o.fills.iter().map(move |f| FillRow {
                    symbol: o.spec.symbol.clone(),
                    side: o.spec.side,
                    qty: f.qty,
                    price: f.price,
                    at: f.at(),
                    fee: f.costs.total,
                    order: o.id.clone(),
                    created_by: o.spec.created_by.clone(),
                    managed_by: o.spec.managed_by.clone(),
                    strategy: o.spec.strategy.clone(),
                })
            })
            .collect();
        out.sort_by(|a, b| a.at.total_cmp(&b.at));
        out
    }

    fn last_price(&self, venue: &str, symbol: &str) -> Option<f64> {
        self.fills(venue).into_iter().rev().find(|f| f.symbol == symbol).map(|f| f.price)
    }

    // ------------------------------------------------------------------ positions

    /// Shares held now in today's units.
    pub fn position_qty(&self, venue: &str, symbol: &str) -> f64 {
        let now = self.now();
        self.fills(venue)
            .iter()
            .filter(|f| f.symbol == symbol)
            .map(|f| f.side.sign() * f.qty * self.split_factor(symbol, f.at, now))
            .sum()
    }

    /// Open positions from the fills: average cost, P&L at `marks`, costs paid, the entry
    /// order, who placed it and who manages it, and the bracket guarding it.
    pub fn positions(&self, venue: &str, marks: &BTreeMap<String, f64>) -> Vec<Value> {
        struct P {
            qty: f64,
            cost: f64,
            fees: f64,
            realized: f64,
            entry: Option<FillRow>,
            opened: Option<f64>,
        }
        let now = self.now();
        let mut book: BTreeMap<String, P> = BTreeMap::new();
        let mut order: Vec<String> = Vec::new();
        for f in self.fills(venue) {
            let k = self.split_factor(&f.symbol, f.at, now);
            let (qty, px) = (f.qty * k, f.price / k);
            if !book.contains_key(&f.symbol) {
                order.push(f.symbol.clone());
            }
            let p = book.entry(f.symbol.clone()).or_insert(P {
                qty: 0.0,
                cost: 0.0,
                fees: 0.0,
                realized: 0.0,
                entry: None,
                opened: None,
            });
            let signed = f.side.sign() * qty;
            p.fees += f.fee;
            if p.qty == 0.0 || (p.qty > 0.0) == (signed > 0.0) {
                if p.qty == 0.0 {
                    p.opened = Some(f.at);
                    p.realized = 0.0;
                    p.fees = f.fee;
                    p.entry = Some(f);
                }
                p.cost += signed * px;
                p.qty += signed;
            } else {
                let avg = p.cost / p.qty;
                let closed = signed.abs().min(p.qty.abs()) * p.qty.signum();
                p.realized += closed * (px - avg);
                p.qty -= closed;
                p.cost = avg * p.qty;
                let rest = signed + closed;
                if p.qty.abs() < 1e-9 && rest.abs() > 1e-9 {
                    p.qty = rest;
                    p.cost = rest * px;
                    p.opened = Some(f.at);
                    p.entry = Some(f);
                }
            }
        }
        let guards: Vec<&Order> = self.led.book().open_orders(venue).collect();
        let broker = Self::broker(venue);
        order
            .into_iter()
            .filter_map(|s| {
                let p = book.remove(&s)?;
                if p.qty.abs() < 1e-9 {
                    return None;
                }
                let avg = p.cost / p.qty;
                let mark = marks.get(&s).copied().unwrap_or(avg);
                let pl = (mark - avg) * p.qty;
                let tp = guards
                    .iter()
                    .find(|o| o.spec.symbol == s && o.spec.role == Role::Tp)
                    .and_then(|o| o.spec.limit_price);
                let sl = guards
                    .iter()
                    .find(|o| o.spec.symbol == s && o.spec.role == Role::Sl)
                    .and_then(|o| o.spec.stop_price);
                let e = p.entry.as_ref();
                // Who manages it now: the entry order's manager (a hand-over moves it).
                let managed = e.and_then(|e| self.led.book().orders.get(&e.order)).map_or_else(
                    || e.map(|e| e.managed_by.clone()),
                    |o| Some(o.spec.managed_by.clone()),
                );
                Some(json!({
                    "venue": venue,
                    "broker": broker,
                    "symbol": s,
                    "qty": p.qty.abs(),
                    "side": if p.qty > 0.0 { "long" } else { "short" },
                    "avg_entry_price": (avg * 1e4).round() / 1e4,
                    "current_price": mark,
                    "market_value": round2(mark * p.qty),
                    "usd_rate": 1.0,
                    "unrealized_pl": round2(pl - p.fees),
                    "unrealized_plpc": if avg != 0.0 { (mark / avg - 1.0) * p.qty.signum() } else { 0.0 },
                    "fees": round2(p.fees),
                    "realized_pl": round2(p.realized),
                    "opened_at": p.opened,
                    "entry_order": e.map(|e| e.order.clone()),
                    "created_by": e.map(|e| e.created_by.clone()),
                    "managed_by": managed,
                    "strategy": e.map(|e| e.strategy.clone()),
                    "take_profit": tp,
                    "stop_loss": sl,
                }))
            })
            .collect()
    }

    // ------------------------------------------------------------------ money

    /// Each dividend the venue's positions received (long) or paid (short): symbol,
    /// ex-time, shares held then (today's units), amount per share and the cash it made.
    pub fn dividend_list(&self, venue: &str) -> Vec<Value> {
        let now = self.now();
        let mut by: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
        for f in self.fills(venue) {
            let k = self.split_factor(&f.symbol, f.at, now);
            by.entry(f.symbol.clone()).or_default().push((f.at, f.side.sign() * f.qty * k));
        }
        let mut out: Vec<(f64, Value)> = Vec::new();
        for (sym, fs) in by {
            let first = fs.first().map_or(f64::INFINITY, |x| x.0);
            for (ex, rate) in self.actions.dividends(&sym) {
                if ex > now || ex <= first {
                    continue;
                }
                let held: f64 = fs.iter().filter(|(t, _)| *t < ex).map(|(_, q)| q).sum();
                if held.abs() < 1e-9 {
                    continue;
                }
                out.push((
                    ex,
                    json!({
                        "symbol": sym, "ex": ex, "shares": (held * 1e6).round() / 1e6,
                        "rate": rate, "amount": round2(held * rate),
                    }),
                ));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.into_iter().map(|(_, v)| v).collect()
    }

    pub fn dividends_due(&self, venue: &str) -> f64 {
        round2(self.dividend_list(venue).iter().filter_map(|d| d["amount"].as_f64()).sum())
    }

    /// Cash: the start, less fees, plus sales, less buys, plus dividends.
    pub fn cash(&self, venue: &str) -> f64 {
        let mut c = self.start_cash(venue);
        for f in self.fills(venue) {
            c -= f.fee;
            c -= f.side.sign() * f.qty * f.price;
        }
        round2(c + self.dividends_due(venue))
    }

    /// Cash and the positions at their entry prices.
    pub fn equity(&self, venue: &str) -> f64 {
        let held: f64 = self
            .positions(venue, &BTreeMap::new())
            .iter()
            .map(|p| {
                let q = p["qty"].as_f64().unwrap_or(0.0);
                let signed = if p["side"] == "short" { -q } else { q };
                signed * p["avg_entry_price"].as_f64().unwrap_or(0.0)
            })
            .sum();
        round2(self.cash(venue) + held)
    }

    /// What a working entry order holds: its notional at its price (limit, else stop,
    /// else `last`) plus the broker's estimated costs; exits and child orders hold nothing.
    pub fn order_reserve(&self, row: &Value, broker: &str, last: Option<f64>) -> f64 {
        if row["role"].as_str().unwrap_or("entry") != "entry" || !row["parent_id"].is_null() {
            return 0.0;
        }
        let status = row["status"].as_str();
        if !matches!(status, None | Some("new" | "open" | "accepted" | "partially_filled")) {
            return 0.0;
        }
        let px = row["limit_price"].as_f64().or(row["stop_price"].as_f64()).or(last);
        let Some(px) = px.filter(|p| *p > 0.0) else { return 0.0 };
        let qty = row["qty"].as_f64().unwrap_or(0.0).abs();
        let side = if row["side"] == "sell" { Side::Sell } else { Side::Buy };
        let fees = costs::order_costs(&self.data, broker, side, qty, px, self.now() as i64, None)
            .map_or(0.0, |c| c.total);
        round2(qty * px + fees)
    }

    /// What a new stock entry may still spend during the day: a margin account with
    /// $2,000 of equity or more holds up to 4x its equity, below that 1x; the positions at
    /// their entry prices and the working entry orders use it up.
    pub fn buying_power(&self, venue: &str) -> f64 {
        let eq = self.equity(venue);
        let margin = self.account(venue)["type"] == "margin" && eq >= MARGIN_MIN;
        let gross: f64 = self
            .positions(venue, &BTreeMap::new())
            .iter()
            .map(|p| {
                p["qty"].as_f64().unwrap_or(0.0).abs()
                    * p["avg_entry_price"].as_f64().unwrap_or(0.0)
            })
            .sum();
        let broker = Self::broker(venue);
        let held: f64 = self
            .orders(Some(venue), "open", 10_000)
            .iter()
            .map(|o| {
                let sym = o["symbol"].as_str().unwrap_or("");
                self.order_reserve(o, broker, self.last_price(venue, sym))
            })
            .sum();
        round2(if margin { INTRADAY_MULT } else { 1.0 } * eq - gross - held)
    }

    /// Cash less the proceeds of today's sales (T+1: a sale settles the next business day).
    pub fn settled_cash(&self, venue: &str) -> f64 {
        let now = self.now();
        let today = ny_day(now);
        let unsettled: f64 = self
            .fills(venue)
            .iter()
            .filter(|f| {
                f.side == Side::Sell && f.at >= now - 4.0 * 86_400.0 && ny_day(f.at) == today
            })
            .map(|f| f.qty * f.price)
            .sum();
        round2(self.cash(venue) - unsettled)
    }

    /// Realised P&L of the New York day of now less its fees.
    pub fn day_pl(&self, venue: &str) -> f64 {
        let day = ny_day(self.now());
        let fills = self.fills(venue);
        let realized = |rs: &[&FillRow]| -> f64 {
            let fees: f64 = rs.iter().map(|f| f.fee).sum();
            let mut book: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
            let mut out = 0.0;
            for f in rs {
                let (q0, avg) = book.get(f.symbol.as_str()).copied().unwrap_or((0.0, 0.0));
                let signed = f.side.sign() * f.qty;
                if q0 == 0.0 || (q0 > 0.0) == (signed > 0.0) {
                    let n = q0 + signed;
                    book.insert(&f.symbol, (n, (q0 * avg + signed * f.price) / n));
                    continue;
                }
                let closed = signed.abs().min(q0.abs()) * q0.signum();
                out += closed * (f.price - avg);
                let (n, rest) = (q0 - closed, signed + closed);
                let next =
                    if n.abs() < 1e-9 && rest.abs() > 1e-9 { (rest, f.price) } else { (n, avg) };
                book.insert(&f.symbol, next);
            }
            out - fees
        };
        let before: Vec<&FillRow> = fills.iter().filter(|f| ny_day(f.at) < day).collect();
        let upto: Vec<&FillRow> = fills.iter().filter(|f| ny_day(f.at) <= day).collect();
        round2(realized(&upto) - realized(&before))
    }

    /// Whether Alpaca lends `symbol` for a short (`data/emu/borrow.json`, kept fresh by
    /// the API from the asset list); `None` without a list: the emulator does not block.
    pub fn easy_to_borrow(&self, symbol: &str) -> Option<bool> {
        let d = self.read_json("borrow.json");
        let etb = d.get("etb")?.as_array()?;
        if etb.is_empty() {
            return None;
        }
        Some(etb.iter().any(|s| s.as_str() == Some(symbol)))
    }

    // ------------------------------------------------------------------ orders

    fn limits(
        &self,
        venue: &str,
        symbol: &str,
        qty: f64,
        price: Option<f64>,
    ) -> Result<(), Refused> {
        let acc = self.account(venue);
        let px = price.or_else(|| self.last_price(venue, symbol));
        let num = |k: &str| acc.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        let cap = num("max_order_usd");
        if cap > 0.0
            && let Some(px) = px
        {
            let worth = qty * px;
            if worth > cap {
                return Err(no(format!(
                    "the order is worth ${}: the limit is ${}",
                    thousands(worth),
                    thousands(cap)
                )));
            }
        }
        let most = num("max_positions") as usize;
        if most > 0
            && self.position_qty(venue, symbol).abs() < 1e-9
            && self.positions(venue, &BTreeMap::new()).len() >= most
        {
            return Err(no(format!("{most} positions are open: the limit is {most}")));
        }
        let stop = num("max_day_loss");
        if stop > 0.0 && self.day_pl(venue) <= -stop {
            return Err(no(format!(
                "today's loss reached ${}: no new entries until tomorrow",
                thousands(stop)
            )));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn rules(
        &self,
        venue: &str,
        symbol: &str,
        side: Side,
        qty: f64,
        price: Option<f64>,
        extended: bool,
        tif: &str,
    ) -> Result<(), Refused> {
        if Self::broker(venue) != "Alpaca" {
            return Ok(());
        }
        if extended && tif != "day" {
            return Err(no("extended hours take limit DAY orders only"));
        }
        let acc = self.account(venue);
        let cash_acc = acc["type"] == "cash";
        let held = self.position_qty(venue, symbol);
        if side == Side::Sell && held <= 0.0 {
            if cash_acc {
                return Err(no("a cash account cannot sell short"));
            }
            if self.equity(venue) < MARGIN_MIN {
                return Err(no("short selling needs at least $2,000 of equity"));
            }
            if self.easy_to_borrow(symbol) == Some(false) {
                return Err(no(format!(
                    "{symbol} is not easy to borrow at Alpaca: it cannot be sold short"
                )));
            }
        }
        let adds = (side == Side::Buy && held >= 0.0) || (side == Side::Sell && held <= 0.0);
        let px = price.or_else(|| self.last_price(venue, symbol));
        if adds
            && !cash_acc
            && let Some(px) = px
        {
            let left = self.buying_power(venue);
            if qty * px > left {
                let mult = if self.equity(venue) >= MARGIN_MIN {
                    format!("{}x", INTRADAY_MULT as i64)
                } else {
                    "1x (under $2,000 of equity)".into()
                };
                return Err(no(format!(
                    "not enough buying power: the order is ${}, ${} is left at {mult}",
                    thousands(qty * px),
                    thousands(left.max(0.0))
                )));
            }
        }
        if side == Side::Buy
            && cash_acc
            && let Some(p) = price
            && qty * p > self.settled_cash(venue)
        {
            return Err(no("a cash account spends settled cash only (sales settle T+1)"));
        }
        Ok(())
    }

    /// Places an order with the account's rules; returns its row.
    pub fn submit(&mut self, venue: &str, o: OrderIn) -> Result<Value, Refused> {
        if !venues::is_emulated(venue) {
            return Err(no(format!("{venue} is not an emulated account")));
        }
        o.validate().map_err(no)?;
        if !o.client_id.is_empty() && self.by_client_id(venue, &o.client_id).is_some() {
            return Err(no("client_order_id must be unique"));
        }
        let symbol = o.symbol.trim().to_ascii_uppercase();
        let side = side_of(&o.side)?;
        let kind = match o.kind.as_str() {
            "market" => OrderType::Market,
            "limit" => OrderType::Limit,
            "stop" => OrderType::Stop,
            "stop_limit" => OrderType::StopLimit,
            _ => return Err(no("type: market, limit, stop or stop_limit")),
        };
        if matches!(kind, OrderType::Limit | OrderType::StopLimit) && o.limit_price.is_none() {
            return Err(no(format!("a {} order needs a limit price", o.kind)));
        }
        if matches!(kind, OrderType::Stop | OrderType::StopLimit) && o.stop_price.is_none() {
            return Err(no(format!("a {} order needs a stop price", o.kind)));
        }
        if symbol.contains('/') || crate::fx_like(&symbol) {
            return Err(no("currency pairs are not traded at Alpaca: US stocks only"));
        }
        if o.extended && kind != OrderType::Limit {
            return Err(no("extended hours take limit orders only"));
        }
        let tif = match o.tif.as_str() {
            "day" => Tif::Day,
            "gtc" => Tif::Gtc,
            _ => return Err(no("time in force: day or gtc")),
        };
        let role = match o.role.as_str() {
            "tp" => Role::Tp,
            "sl" => Role::Sl,
            "exit" => Role::Exit,
            _ => Role::Entry,
        };
        let price = o.limit_price.or(o.stop_price);
        if role == Role::Entry {
            self.rules(venue, &symbol, side, o.qty, price, o.extended, &o.tif)?;
            self.limits(venue, &symbol, o.qty, price)?;
        }
        let by = o.created_by.clone();
        let spec = OrderSpec {
            venue: venue.into(),
            symbol,
            side,
            qty: o.qty,
            kind,
            limit_price: o.limit_price,
            stop_price: o.stop_price,
            tif,
            extended: o.extended,
            take_profit: o.take_profit,
            stop_loss: o.stop_loss,
            managed_by: o.managed_by.filter(|m| !m.is_empty()).unwrap_or_else(|| by.clone()),
            created_by: by,
            strategy: o.strategy,
            reason: o.reason,
            parent_id: None,
            role,
            oco: None,
            client_id: o.client_id,
        };
        let placed = self.led.place(spec)?;
        self.order(&placed.id)
    }

    /// The book, for the order path's broker over the emulator.
    pub fn book(&self) -> &crate::Book {
        self.led.book()
    }

    /// The order of `venue` with the order path's client id.
    pub fn by_client_id(&self, venue: &str, client_id: &str) -> Option<&crate::book::Order> {
        self.led
            .book()
            .orders
            .values()
            .find(|o| o.spec.venue == venue && o.spec.client_id == client_id)
    }

    /// Moves an open stop order's price (trailing); returns its row.
    pub fn move_stop(&mut self, id: &str, stop: f64) -> Result<Value, Refused> {
        self.led.move_stop(id, stop)?;
        self.order(id)
    }

    /// Cancels an open order; returns its row.
    pub fn cancel(&mut self, id: &str, why: &str) -> Result<Value, Refused> {
        let o = self.led.book().orders.get(id).ok_or_else(|| no("no such order"))?;
        if !o.status.is_open() {
            let s = serde_json::to_value(o.status).unwrap_or(Value::Null);
            return Err(no(format!("the order is already {}", s.as_str().unwrap_or(""))));
        }
        self.led.cancel(id, why)?;
        self.order(id)
    }

    /// Cancels the position's open orders and sends a limit order for all of it at the
    /// near side of the market now (`quote`): a close never goes at market.
    pub fn close(
        &mut self,
        venue: &str,
        symbol: &str,
        by: &str,
        quote: Option<&Quote>,
    ) -> Result<Value, Refused> {
        let symbol = symbol.trim().to_ascii_uppercase();
        let qty = self.position_qty(venue, &symbol);
        if qty.abs() < 1e-9 {
            return Err(no(format!("no {symbol} position in {venue}")));
        }
        let side = if qty > 0.0 { Side::Sell } else { Side::Buy };
        let Some(limit) = closing_limit(side, quote) else {
            return Err(no(format!("no quote for {symbol} now: the closing limit has no price")));
        };
        let open: Vec<String> = self
            .led
            .book()
            .open_orders(venue)
            .filter(|o| o.spec.symbol == symbol)
            .map(|o| o.id.clone())
            .collect();
        for id in open {
            self.led.cancel(&id, &format!("canceled to close the position ({by})"))?;
        }
        let mut o = OrderIn::market(&symbol, side.as_str(), qty.abs(), by);
        o.kind = "limit".into();
        o.limit_price = Some(limit);
        o.role = "exit".into();
        o.reason = "close the position at a limit near the market".into();
        self.submit(venue, o)
    }

    /// Hands the position (its orders included) to another agent or the user.
    pub fn set_manager(&mut self, venue: &str, symbol: &str, agent: &str) -> Result<(), Refused> {
        let symbol = symbol.trim().to_ascii_uppercase();
        let mut m = self.read_json("managers.json");
        m.insert(format!("{venue}:{symbol}"), json!(agent));
        self.write_json("managers.json", &m)?;
        if venues::is_emulated(venue) {
            self.led.set_manager(venue, &symbol, agent)?;
        }
        Ok(())
    }

    /// Fills, triggers and expires the open orders of `venues` against `quotes` at
    /// `now_ms` with each broker's costs (`max_age_s`: a replay of bars allows older).
    pub fn tick(
        &mut self,
        quotes: &BTreeMap<String, Quote>,
        now_ms: i64,
        max_age_s: Option<f64>,
        venues: &[&str],
    ) -> Result<Vec<Event>, Refused> {
        let accounts: BTreeMap<String, Map<String, Value>> =
            crate::venues::emulated().map(|v| (v.to_string(), self.account(v))).collect();
        let data = self.data.clone();
        let fees = move |o: &Order, qty: f64, px: f64, t: i64| {
            let v = o.spec.venue.as_str();
            costs::order_costs(&data, Self::broker(v), o.spec.side, qty, px, t, accounts.get(v))
                .unwrap_or_else(|_| costs::alpaca(o.spec.side, qty, px, t))
        };
        self.led.tick_with(quotes, &TickWith { now_ms, max_age_s, fees: &fees, venues })
    }

    // ------------------------------------------------------------------ the story

    /// Everything that happened to `symbol` on `venue`, oldest first: placed, filled
    /// (price, costs, how), the stop and target, canceled, closed, and who did it.
    pub fn story(&self, venue: &str, symbol: &str) -> Result<Vec<Value>, Refused> {
        let symbol = symbol.trim().to_ascii_uppercase();
        let mut b = crate::book::Book::default();
        let mut out = Vec::new();
        for e in self.led.events()? {
            if let Some(item) = story_item(&b, &e, venue, &symbol) {
                out.push(item);
            }
            b.apply(&e);
        }
        out.sort_by(|a, b| {
            let t = |v: &Value| v["t"].as_f64().unwrap_or(0.0);
            t(a).total_cmp(&t(b))
        });
        Ok(out)
    }

    // ------------------------------------------------------------------ summaries

    /// Cash, value of the positions, equity, P&L since the start and costs paid.
    pub fn summary(&self, venue: &str, marks: &BTreeMap<String, f64>) -> Value {
        let pos = self.positions(venue, marks);
        let cash = self.cash(venue);
        let value: f64 = pos.iter().filter_map(|p| p["market_value"].as_f64()).sum();
        let filled = self.history(Some(venue), 10_000);
        let fees: f64 = filled.iter().filter_map(|o| o["costs"]["total"].as_f64()).sum();
        let start = self.start_cash(venue);
        json!({
            "venue": venue, "start_cash": start, "cash": cash,
            "positions_value": round2(value), "equity": round2(cash + value),
            "pl": round2(cash + value - start), "fees": round2(fees),
            "fills": filled.len(), "positions": pos.len(),
        })
    }

    /// The account's rules and money for the Account window.
    pub fn account_view(&self, venue: &str) -> Value {
        let a = self.account(venue);
        let mut out = a;
        out.insert("buying_power".into(), json!(self.buying_power(venue)));
        out.insert("dividends".into(), json!(self.dividends_due(venue)));
        out.insert("fx_margin".into(), json!(0.0));
        out.insert("free_margin".into(), Value::Null);
        Value::Object(out)
    }

    /// One account's balance: cash, positions, what orders hold, what is free, P&L of the
    /// day (`prev`: the last daily close of a symbol) and since the start.
    pub fn balance(
        &self,
        venue: &str,
        marks: &BTreeMap<String, f64>,
        prev: &dyn Fn(&str) -> Option<f64>,
    ) -> Value {
        let v = venues::by_id(venue);
        let pos = self.positions(venue, marks);
        let orders = self.orders(Some(venue), "open", 200);
        let cash = self.cash(venue);
        let value: f64 = pos.iter().filter_map(|p| p["market_value"].as_f64()).sum();
        let broker = Self::broker(venue);
        let res = round2(
            orders
                .iter()
                .map(|o| {
                    let sym = o["symbol"].as_str().unwrap_or("");
                    let mark = pos
                        .iter()
                        .find(|p| p["symbol"] == sym)
                        .and_then(|p| p["current_price"].as_f64());
                    self.order_reserve(o, broker, mark)
                })
                .sum(),
        );
        let mut day = 0.0;
        for p in &pos {
            let sym = p["symbol"].as_str().unwrap_or("");
            let Some(pc) = prev(sym) else { continue };
            let now = p["current_price"].as_f64().unwrap_or(pc);
            let sign = if p["side"] == "short" { -1.0 } else { 1.0 };
            day += sign * p["qty"].as_f64().unwrap_or(0.0) * (now - pc);
        }
        let start = self.start_cash(venue);
        json!({
            "venue": venue, "name": v.map(|v| v.name), "broker": broker,
            "cash": round2(cash), "positions_value": round2(value),
            "equity": round2(cash + value), "reserved": res,
            "available": round2(cash - res), "buying_power": round2(cash - res),
            "day_pl": round2(day), "pl": round2(cash + value - start),
            "positions": pos.len(), "orders": orders.len(),
        })
    }
}

fn what(spec: &OrderSpec) -> String {
    let price = spec.limit_price.or(spec.stop_price);
    let mut w = format!(
        "{} {} {} {}",
        spec.side.as_str(),
        g(spec.qty),
        spec.symbol,
        spec.kind.as_str().replace('_', " ")
    );
    if let Some(p) = price {
        w.push_str(&format!(" at {}", g(p)));
    }
    match spec.role {
        Role::Tp => format!("take profit: {w}"),
        Role::Sl => format!("stop loss: {w}"),
        Role::Exit => format!("close: {w}"),
        Role::Entry => w,
    }
}

/// The fill's details in words: where the price came from, how late, what it cost.
fn how(q: &Value, c: &Costs) -> String {
    let sl = &q["slippage_bps"];
    let f = |k: &str| sl[k].as_f64().unwrap_or(0.0);
    let mult = sl["mult"].as_f64().unwrap_or(1.0);
    let bps = (f("base") + f("spread") + f("vol")) * mult;
    let fees: Vec<String> = [
        ("commission", c.commission),
        ("sec", c.sec),
        ("taf", c.taf),
        ("cat", c.cat),
        ("fx", c.fx),
    ]
    .iter()
    .filter(|(_, v)| *v != 0.0)
    .map(|(k, v)| format!("{} ${v:.2}", k.to_uppercase()))
    .collect();
    let s = |k: &str| q[k].as_str().map_or_else(|| q[k].to_string(), str::to_string);
    let mut out = format!(
        "price from {} ({}), quote {} s old, {} ms after the order",
        s("source"),
        s("feed"),
        q["age_s"],
        q["latency_ms"]
    );
    if let Some(p) = q["participation"].as_f64().filter(|p| *p != 0.0) {
        out.push_str(&format!(", {} of the minute's volume", pct1(p)));
    }
    out.push_str(&format!(" · slippage {bps:.1} bp"));
    if mult != 1.0 {
        out.push_str(&format!(" ×{}", g(mult)));
    }
    out.push_str(&format!(
        " · fees {}",
        if fees.is_empty() { "none".into() } else { fees.join(", ") }
    ));
    out
}

/// The story line an event adds for `venue`/`symbol`, read against the book before it.
fn story_item(b: &crate::book::Book, e: &Event, venue: &str, symbol: &str) -> Option<Value> {
    let t = e.t_ms as f64 / 1000.0;
    let of =
        |id: &str| b.orders.get(id).filter(|o| o.spec.venue == venue && o.spec.symbol == symbol);
    let item = |id: &str, t: f64, kind: &str, text: String, price: Option<f64>| json!({"order_id": id, "t": t, "kind": kind, "text": text, "price": price});
    match &e.kind {
        EventKind::Placed { id, spec } if spec.venue == venue && spec.symbol == symbol => {
            let mut text = format!("{} · by {}", what(spec), spec.created_by);
            if !spec.reason.is_empty() {
                text.push_str(&format!(" · {}", spec.reason));
            }
            Some(item(id, t, "placed", text, spec.limit_price.or(spec.stop_price)))
        }
        EventKind::Filled { id, qty, price, costs, quote } => {
            let o = of(id)?;
            let q = quote.clone().unwrap_or(Value::Null);
            let at = q["t"].as_f64().unwrap_or(t);
            let before = o.remaining();
            let side = o.spec.side.as_str();
            if before - qty > 1e-9 {
                let text = format!(
                    "{side} {} of {} filled at {price:.2} · costs ${:.2} · {}",
                    g(*qty),
                    g(before),
                    costs.total,
                    how(&q, costs)
                );
                Some(item(id, at, "partial", text, Some(*price)))
            } else {
                let text = format!(
                    "{side} {} filled at {price:.2} (bid {:.2} / ask {:.2}) · costs ${:.2} · {}",
                    g(*qty),
                    q["bid"].as_f64().unwrap_or(0.0),
                    q["ask"].as_f64().unwrap_or(0.0),
                    costs.total,
                    how(&q, costs)
                );
                Some(item(id, at, "filled", text, Some(*price)))
            }
        }
        EventKind::Canceled { id, reason } => {
            of(id)?;
            Some(item(id, t, "canceled", reason.clone(), None))
        }
        EventKind::Expired { id } => {
            of(id)?;
            Some(item(id, t, "expired", "the day order expired at the close".into(), None))
        }
        EventKind::Triggered { id, price } => {
            let o = of(id)?;
            let text = format!(
                "stop {} reached, now a limit at {}",
                g(o.spec.stop_price.unwrap_or(0.0)),
                g(o.spec.limit_price.unwrap_or(0.0))
            );
            Some(item(id, t, "triggered", text, Some(*price)))
        }
        EventKind::Manager { venue: v, symbol: s, agent } if v == venue && s == symbol => {
            Some(item("", t, "manager", format!("managed by {agent}"), None))
        }
        EventKind::CashSet { .. }
        | EventKind::Placed { .. }
        | EventKind::StopMoved { .. }
        | EventKind::Dividend { .. }
        | EventKind::Split { .. }
        | EventKind::Manager { .. } => None,
    }
}
