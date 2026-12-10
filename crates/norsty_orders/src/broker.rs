//! What the order path needs from a broker.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Buy,
    Sell,
}

impl Side {
    pub fn other(self) -> Self {
        match self {
            Self::Buy => Self::Sell,
            Self::Sell => Self::Buy,
        }
    }
}

/// The order types of the broker contract (plan 13.10). A broker lists the ones it takes in
/// its `BrokerCaps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderType {
    Market,
    Limit,
    Stop,
    StopLimit,
    TrailingStop,
}

/// How an order is tied to others: alone, an entry with a stop and a target (bracket), an
/// entry with a stop (one triggers other), or two exits where one fill cancels the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderClass {
    Simple,
    Bracket,
    Oco,
    Oto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeInForce {
    Day,
    /// Good till cancelled.
    Gtc,
    /// At the opening auction.
    Opg,
    /// At the closing auction.
    Cls,
    /// Immediate or cancel.
    Ioc,
    /// Fill or kill.
    Fok,
}

impl OrderType {
    pub fn name(self) -> &'static str {
        match self {
            Self::Market => "market",
            Self::Limit => "limit",
            Self::Stop => "stop",
            Self::StopLimit => "stop_limit",
            Self::TrailingStop => "trailing_stop",
        }
    }
}

impl OrderClass {
    pub fn name(self) -> &'static str {
        match self {
            Self::Simple => "simple",
            Self::Bracket => "bracket",
            Self::Oco => "oco",
            Self::Oto => "oto",
        }
    }
}

impl TimeInForce {
    pub fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Gtc => "gtc",
            Self::Opg => "opg",
            Self::Cls => "cls",
            Self::Ioc => "ioc",
            Self::Fok => "fok",
        }
    }
}

/// An order as sent, with its exits at the broker when given. The type follows the prices:
/// a limit price makes a limit order, a stop price a stop, both a stop limit, a trail a
/// trailing stop. An entry with a stop and a target goes as a bracket, with only a stop as
/// OTO; a lone stop order (`stop_price`) protects a position that has none; an OCO pair
/// (`class`) is two exits of a position, its target and its stop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderRequest {
    pub client_id: String,
    pub symbol: String,
    pub side: Side,
    pub qty: f64,
    pub limit_price: Option<f64>,
    /// A plain stop order at this price (for protecting a position).
    pub stop_price: Option<f64>,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
    /// A trailing stop this many percent from the best price since the order went in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail_percent: Option<f64>,
    /// Set only for an OCO pair; otherwise the class follows the exits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<OrderClass>,
    /// None: good till cancelled when the order holds a stop (exits outlive the day), else
    /// the day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_in_force: Option<TimeInForce>,
}

impl OrderRequest {
    /// A market order without exits; the other fields are set on the result.
    pub fn market(
        client_id: impl Into<String>,
        symbol: impl Into<String>,
        side: Side,
        qty: f64,
    ) -> Self {
        Self {
            client_id: client_id.into(),
            symbol: symbol.into(),
            side,
            qty,
            limit_price: None,
            stop_price: None,
            stop_loss: None,
            take_profit: None,
            trail_percent: None,
            class: None,
            time_in_force: None,
        }
    }

    pub fn order_type(&self) -> OrderType {
        if self.trail_percent.is_some() {
            return OrderType::TrailingStop;
        }
        match (self.limit_price, self.stop_price) {
            (Some(_), Some(_)) => OrderType::StopLimit,
            (None, Some(_)) => OrderType::Stop,
            (Some(_), None) => OrderType::Limit,
            (None, None) => OrderType::Market,
        }
    }

    pub fn order_class(&self) -> OrderClass {
        self.class.unwrap_or(match (self.stop_loss, self.take_profit) {
            (Some(_), Some(_)) => OrderClass::Bracket,
            (Some(_), None) => OrderClass::Oto,
            _ => OrderClass::Simple,
        })
    }

    pub fn time_in_force(&self) -> TimeInForce {
        self.time_in_force.unwrap_or(
            if self.stop_loss.is_some() || self.stop_price.is_some() || self.trail_percent.is_some()
            {
                TimeInForce::Gtc
            } else {
                TimeInForce::Day
            },
        )
    }
}

/// An order as the broker reports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrokerOrder {
    pub id: String,
    pub client_id: String,
    pub symbol: String,
    pub side: Side,
    pub qty: f64,
    pub filled_qty: f64,
    /// The average fill price, when the broker reports one (emu against paper, plan 11.3).
    #[serde(default)]
    pub filled_avg_price: Option<f64>,
    /// `new`, `accepted`, `held`, `filled`, `canceled`, `rejected`, ...
    pub status: String,
    /// `market`, `limit`, `stop`, ...
    pub kind: String,
    pub stop_price: Option<f64>,
    /// `simple`, `bracket`, `oto`, `oco`.
    pub class: String,
    pub legs: Vec<BrokerOrder>,
}

impl BrokerOrder {
    pub fn open(&self) -> bool {
        matches!(
            self.status.as_str(),
            "new"
                | "accepted"
                | "held"
                | "partially_filled"
                | "pending_new"
                | "accepted_for_bidding"
                | "pending_replace"
        )
    }

    /// A stop of any kind: it protects a position and never opens one.
    pub fn is_stop(&self) -> bool {
        matches!(self.kind.as_str(), "stop" | "stop_limit" | "trailing_stop")
    }

    /// This order and its legs, flat.
    pub fn flat(&self) -> Vec<&BrokerOrder> {
        let mut v = vec![self];
        for l in &self.legs {
            v.extend(l.flat());
        }
        v
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub symbol: String,
    /// Negative for a short.
    pub qty: f64,
    pub avg_price: f64,
}

#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    #[error("{status}: {message}")]
    Http { status: u16, message: String },
    #[error("network: {0}")]
    Network(String),
    #[error("unexpected answer: {0}")]
    Shape(String),
    /// The broker does not have this (see its `BrokerCaps` in `norsty_alpaca::contract`).
    #[error("not supported by this broker: {0}")]
    Unsupported(String),
}

/// A broker's trading side, as the order path uses it.
pub trait Broker: Send + Sync {
    /// The broker's time, epoch milliseconds.
    fn clock(&self) -> impl Future<Output = Result<i64, BrokerError>> + Send;
    fn submit(
        &self,
        o: &OrderRequest,
    ) -> impl Future<Output = Result<BrokerOrder, BrokerError>> + Send;
    fn by_client_id(
        &self,
        client_id: &str,
    ) -> impl Future<Output = Result<Option<BrokerOrder>, BrokerError>> + Send;
    /// Open orders, with their legs.
    fn open_orders(&self) -> impl Future<Output = Result<Vec<BrokerOrder>, BrokerError>> + Send;
    fn positions(&self) -> impl Future<Output = Result<Vec<Position>, BrokerError>> + Send;
    /// Moves a stop order's price (a trailing stop moves by replacement).
    fn replace_stop(
        &self,
        order_id: &str,
        stop: f64,
    ) -> impl Future<Output = Result<BrokerOrder, BrokerError>> + Send;
    fn cancel(&self, order_id: &str) -> impl Future<Output = Result<(), BrokerError>> + Send;
}
