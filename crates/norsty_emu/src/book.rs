//! The book as a fold of the events: cash by account, positions with average cost and
//! realised P&L, orders with their state. `Book::replay(events)` rebuilds any moment.

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use serde::Serialize;

use crate::events::{Costs, Event, EventKind, OrderSpec, Role, Side};

/// Where an order is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    New,
    Triggered,
    PartiallyFilled,
    Filled,
    Canceled,
    Expired,
}

impl Status {
    pub const fn is_open(self) -> bool {
        matches!(self, Self::New | Self::Triggered | Self::PartiallyFilled)
    }
}

/// One fill of an order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fill {
    pub qty: f64,
    pub price: f64,
    pub costs: Costs,
    pub t_ms: i64,
    /// The quote it filled on and how (source, age, latency, participation, slippage).
    pub quote: Option<serde_json::Value>,
}

impl Fill {
    /// When it filled: the quote's moment (a replay of bars fills in the past), else the
    /// event's, in epoch seconds.
    pub fn at(&self) -> f64 {
        self.quote
            .as_ref()
            .and_then(|q| q.get("t"))
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(self.t_ms as f64 / 1000.0)
    }
}

/// An order and what happened to it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Order {
    pub id: String,
    #[serde(flatten)]
    pub spec: OrderSpec,
    pub status: Status,
    pub created_ms: i64,
    pub fills: Vec<Fill>,
}

impl Order {
    pub fn filled_qty(&self) -> f64 {
        self.fills.iter().map(|f| f.qty).sum()
    }

    pub fn remaining(&self) -> f64 {
        (self.spec.qty - self.filled_qty()).max(0.0)
    }

    /// The average fill price.
    pub fn fill_price(&self) -> Option<f64> {
        let q = self.filled_qty();
        (q > 0.0).then(|| self.fills.iter().map(|f| f.qty * f.price).sum::<f64>() / q)
    }
}

/// A position from its fills.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Position {
    pub venue: String,
    pub symbol: String,
    /// Signed: negative is short.
    pub qty: f64,
    pub cost: f64,
    pub fees: f64,
    pub realized: f64,
    pub opened_ms: i64,
    pub entry_order: Option<String>,
    pub managed_by: Option<String>,
}

impl Position {
    pub fn avg(&self) -> f64 {
        if self.qty == 0.0 { 0.0 } else { self.cost / self.qty }
    }
}

/// The whole book at one moment.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Book {
    pub start_cash: BTreeMap<String, Decimal>,
    pub cash: BTreeMap<String, Decimal>,
    pub orders: BTreeMap<String, Order>,
    /// Order ids in the order they were placed.
    pub order_seq: Vec<String>,
    pub positions: BTreeMap<(String, String), Position>,
    pub dividends: BTreeMap<String, Decimal>,
    pub last_seq: u64,
    pub at_ms: i64,
}

fn dec(x: f64) -> Decimal {
    Decimal::from_f64(x).unwrap_or_default().round_dp(8)
}

impl Book {
    /// The book after `events`.
    pub fn replay<'a>(events: impl IntoIterator<Item = &'a Event>) -> Self {
        let mut b = Self::default();
        for e in events {
            b.apply(e);
        }
        b
    }

    /// Folds one event in.
    pub fn apply(&mut self, e: &Event) {
        self.last_seq = e.seq;
        self.at_ms = e.t_ms;
        match &e.kind {
            EventKind::CashSet { venue, cash } => {
                // A reset: the start cash changes and so does the cash, by the difference.
                let old = self.start_cash.get(venue).copied().unwrap_or_default();
                *self.cash.entry(venue.clone()).or_default() += *cash - old;
                self.start_cash.insert(venue.clone(), *cash);
            }
            EventKind::Placed { id, spec } => {
                self.orders.insert(
                    id.clone(),
                    Order {
                        id: id.clone(),
                        spec: spec.clone(),
                        status: Status::New,
                        created_ms: e.t_ms,
                        fills: Vec::new(),
                    },
                );
                self.order_seq.push(id.clone());
            }
            EventKind::Triggered { id, .. } => {
                if let Some(o) = self.orders.get_mut(id) {
                    o.status = Status::Triggered;
                }
            }
            EventKind::Canceled { id, .. } => {
                if let Some(o) = self.orders.get_mut(id) {
                    o.status = Status::Canceled;
                }
            }
            EventKind::StopMoved { id, stop } => {
                if let Some(o) = self.orders.get_mut(id) {
                    o.spec.stop_price = Some(*stop);
                }
            }
            EventKind::Expired { id } => {
                if let Some(o) = self.orders.get_mut(id) {
                    o.status = Status::Expired;
                }
            }
            EventKind::Filled { id, qty, price, costs, quote } => {
                let Some(o) = self.orders.get_mut(id) else { return };
                o.fills.push(Fill {
                    qty: *qty,
                    price: *price,
                    costs: costs.clone(),
                    t_ms: e.t_ms,
                    quote: quote.clone(),
                });
                o.status =
                    if o.remaining() <= 1e-9 { Status::Filled } else { Status::PartiallyFilled };
                let (venue, symbol, side) =
                    (o.spec.venue.clone(), o.spec.symbol.clone(), o.spec.side);
                let (oid, manager) = (o.id.clone(), o.spec.managed_by.clone());
                let cash = self.cash.entry(venue.clone()).or_default();
                *cash -= dec(costs.total);
                *cash += dec(-side.sign() * qty * price);
                let signed = side.sign() * qty;
                let p =
                    self.positions.entry((venue.clone(), symbol.clone())).or_insert_with(|| {
                        Position {
                            venue,
                            symbol,
                            qty: 0.0,
                            cost: 0.0,
                            fees: 0.0,
                            realized: 0.0,
                            opened_ms: e.t_ms,
                            entry_order: None,
                            managed_by: None,
                        }
                    });
                p.fees += costs.total;
                if p.qty == 0.0 || (p.qty > 0.0) == (signed > 0.0) {
                    if p.qty == 0.0 {
                        p.entry_order = Some(oid);
                        p.opened_ms = e.t_ms;
                        p.realized = 0.0;
                        p.fees = costs.total;
                        p.managed_by = Some(manager);
                    }
                    p.cost += signed * price;
                    p.qty += signed;
                } else {
                    let avg = p.avg();
                    let closed = signed.abs().min(p.qty.abs()) * p.qty.signum();
                    p.realized += closed * (price - avg);
                    p.qty -= closed;
                    p.cost = avg * p.qty;
                    let rest = signed + closed;
                    if p.qty.abs() < 1e-9 && rest.abs() > 1e-9 {
                        p.qty = rest;
                        p.cost = rest * price;
                        p.entry_order = Some(oid);
                        p.opened_ms = e.t_ms;
                    }
                }
                if p.qty.abs() < 1e-9 {
                    p.qty = 0.0;
                    p.cost = 0.0;
                }
            }
            EventKind::Dividend { venue, amount, .. } => {
                *self.cash.entry(venue.clone()).or_default() += *amount;
                *self.dividends.entry(venue.clone()).or_default() += *amount;
            }
            EventKind::Split { symbol, ratio } => {
                for p in self.positions.values_mut().filter(|p| &p.symbol == symbol) {
                    p.qty *= ratio;
                }
                for o in self
                    .orders
                    .values_mut()
                    .filter(|o| &o.spec.symbol == symbol && o.status.is_open())
                {
                    o.spec.qty *= ratio;
                    for f in &mut o.fills {
                        f.qty *= ratio;
                        f.price /= ratio;
                    }
                    o.spec.limit_price = o.spec.limit_price.map(|x| x / ratio);
                    o.spec.stop_price = o.spec.stop_price.map(|x| x / ratio);
                    o.spec.take_profit = o.spec.take_profit.map(|x| x / ratio);
                    o.spec.stop_loss = o.spec.stop_loss.map(|x| x / ratio);
                }
            }
            EventKind::Manager { venue, symbol, agent } => {
                if let Some(p) = self.positions.get_mut(&(venue.clone(), symbol.clone())) {
                    p.managed_by = Some(agent.clone());
                }
                // The position's orders (open or done) go with it to the new manager.
                for o in self
                    .orders
                    .values_mut()
                    .filter(|o| &o.spec.venue == venue && &o.spec.symbol == symbol)
                {
                    o.spec.managed_by.clone_from(agent);
                }
            }
        }
    }

    /// Cash of an account, to the cent.
    pub fn cash(&self, venue: &str) -> f64 {
        self.cash.get(venue).copied().unwrap_or_default().round_dp(2).to_f64().unwrap_or(0.0)
    }

    /// Open positions of an account.
    pub fn open_positions(&self, venue: &str) -> impl Iterator<Item = &Position> {
        self.positions.values().filter(move |p| p.venue == venue && p.qty != 0.0)
    }

    pub fn position_qty(&self, venue: &str, symbol: &str) -> f64 {
        self.positions.get(&(venue.to_string(), symbol.to_string())).map_or(0.0, |p| p.qty)
    }

    /// Equity at `marks` (a position without a mark counts at its average cost).
    pub fn equity(&self, venue: &str, marks: &BTreeMap<String, f64>) -> f64 {
        let held: f64 = self
            .open_positions(venue)
            .map(|p| p.qty * marks.get(&p.symbol).copied().unwrap_or(p.avg()))
            .sum();
        ((self.cash(venue) + held) * 100.0).round() / 100.0
    }

    /// Open orders of an account (all when `venue` is empty), in placing order.
    pub fn open_orders<'a>(&'a self, venue: &'a str) -> impl Iterator<Item = &'a Order> + 'a {
        self.order_seq
            .iter()
            .filter_map(|id| self.orders.get(id))
            .filter(move |o| o.status.is_open() && (venue.is_empty() || o.spec.venue == venue))
    }

    /// The take profit and stop loss guarding a position.
    pub fn guards(&self, venue: &str, symbol: &str) -> (Option<f64>, Option<f64>) {
        let g: Vec<&Order> = self.open_orders(venue).filter(|o| o.spec.symbol == symbol).collect();
        (
            g.iter().find(|o| o.spec.role == Role::Tp).and_then(|o| o.spec.limit_price),
            g.iter().find(|o| o.spec.role == Role::Sl).and_then(|o| o.spec.stop_price),
        )
    }

    /// The side a position needs to be closed.
    pub fn closing_side(&self, venue: &str, symbol: &str) -> Option<(Side, f64)> {
        let q = self.position_qty(venue, symbol);
        (q != 0.0).then(|| (if q > 0.0 { Side::Sell } else { Side::Buy }, q.abs()))
    }
}
