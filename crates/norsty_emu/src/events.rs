//! The events of the ledger. Append only; a correction is a new event.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Buy,
    Sell,
}

impl Side {
    pub const fn sign(self) -> f64 {
        match self {
            Self::Buy => 1.0,
            Self::Sell => -1.0,
        }
    }
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
        }
    }
    pub const fn other(self) -> Self {
        match self {
            Self::Buy => Self::Sell,
            Self::Sell => Self::Buy,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderType {
    Market,
    Limit,
    Stop,
    StopLimit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tif {
    Day,
    Gtc,
    Ioc,
}

/// An entry, the take profit / stop loss guarding a position, or a close of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Entry,
    Tp,
    Sl,
    Exit,
}

impl Role {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Entry => "entry",
            Self::Tp => "tp",
            Self::Sl => "sl",
            Self::Exit => "exit",
        }
    }
}

impl OrderType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Market => "market",
            Self::Limit => "limit",
            Self::Stop => "stop",
            Self::StopLimit => "stop_limit",
        }
    }
}

impl Tif {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Gtc => "gtc",
            Self::Ioc => "ioc",
        }
    }
}

/// What an order asks for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderSpec {
    pub venue: String,
    pub symbol: String,
    pub side: Side,
    pub qty: f64,
    #[serde(rename = "type")]
    pub kind: OrderType,
    pub limit_price: Option<f64>,
    pub stop_price: Option<f64>,
    pub tif: Tif,
    pub extended: bool,
    pub take_profit: Option<f64>,
    pub stop_loss: Option<f64>,
    pub created_by: String,
    pub managed_by: String,
    pub strategy: String,
    pub reason: String,
    pub parent_id: Option<String>,
    pub role: Role,
    pub oco: Option<String>,
    /// The order path's idempotent id (`nrs-…`), unique per venue; empty for others.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub client_id: String,
}

/// The fees of a fill.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Costs {
    pub commission: f64,
    pub sec: f64,
    pub taf: f64,
    pub cat: f64,
    pub fx: f64,
    pub total: f64,
}

/// What happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventKind {
    /// An account's start cash (or a reset of it).
    CashSet {
        venue: String,
        cash: Decimal,
    },
    Placed {
        id: String,
        spec: OrderSpec,
    },
    /// A stop reached: a stop-limit order is now a limit order.
    Triggered {
        id: String,
        price: f64,
    },
    /// A part or all of an order filled.
    Filled {
        id: String,
        qty: f64,
        price: f64,
        costs: Costs,
        quote: Option<serde_json::Value>,
    },
    Canceled {
        id: String,
        reason: String,
    },
    /// A stop order's price moved (a trailing stop moves by replacement at Alpaca; here
    /// the same order keeps its id and its OCO pair).
    StopMoved {
        id: String,
        stop: f64,
    },
    Expired {
        id: String,
    },
    /// Cash for each share held over the close before the ex-date.
    Dividend {
        venue: String,
        symbol: String,
        per_share: f64,
        qty: f64,
        amount: Decimal,
    },
    /// N new shares for one: quantities multiply, prices divide.
    Split {
        symbol: String,
        ratio: f64,
    },
    /// Who manages a position.
    Manager {
        venue: String,
        symbol: String,
        agent: String,
    },
}

/// An event with its place in the log and its time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    /// Epoch milliseconds (from the ledger's clock).
    pub t_ms: i64,
    #[serde(flatten)]
    pub kind: EventKind,
}
