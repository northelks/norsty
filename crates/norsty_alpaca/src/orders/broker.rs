//! What the order path needs from a broker.

use serde::{Deserialize, Serialize};

use crate::BrokerError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Buy,
    Sell,
}

impl Side {
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Buy => Self::Sell,
            Self::Sell => Self::Buy,
        }
    }
}

/// The two orders Norsty sends.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum OrderKind {
    /// At the market; with a stop it goes in as one order that triggers the other (OTO).
    Market { stop_loss: Option<f64> },
    /// The stop that protects a position.
    Stop { price: f64 },
}

impl OrderKind {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Market { stop_loss: _ } => "market",
            Self::Stop { price: _ } => "stop",
        }
    }
}

/// An order as sent.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OrderRequest {
    pub client_id: String,
    pub symbol: String,
    pub side: Side,
    pub qty: f64,
    #[serde(flatten)]
    pub kind: OrderKind,
}

/// An order as the broker reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct BrokerOrder {
    pub id: String,
    pub client_id: String,
    pub symbol: String,
    pub side: Side,
    pub qty: f64,
    pub filled_qty: f64,
    pub filled_avg_price: Option<f64>,
    /// `new`, `accepted`, `held`, `filled`, `canceled`, `rejected`, ...
    pub status: String,
    /// `market`, `limit`, `stop`, ...
    pub kind: String,
    pub stop_price: Option<f64>,
    pub legs: Vec<Self>,
}

impl BrokerOrder {
    #[must_use]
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
    #[must_use]
    pub fn is_stop(&self) -> bool {
        matches!(self.kind.as_str(), "stop" | "stop_limit" | "trailing_stop")
    }

    /// This order and its legs, flat.
    #[must_use]
    pub fn flat(&self) -> Vec<&Self> {
        std::iter::once(self).chain(self.legs.iter().flat_map(Self::flat)).collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Position {
    pub symbol: String,
    /// Negative for a short.
    pub qty: f64,
    pub avg_price: f64,
    /// What a share is worth now.
    pub price: f64,
}

/// A broker's trading side, as the order path uses it.
pub trait Broker: Send + Sync {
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
    fn cancel(&self, order_id: &str) -> impl Future<Output = Result<(), BrokerError>> + Send;
}
