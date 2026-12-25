//! What `norsty serve` sends by itself: the market and the paper account as notifications,
//! each with one name from the feed to the Terminal.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::paper::{PaperAccount, PaperOrder, PaperPosition};

/// A notification, but for its `jsonrpc` field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "method", content = "params")]
pub enum Event {
    /// A trade.
    #[serde(rename = "market.trade")]
    Trade {
        #[serde(rename = "s")]
        symbol: String,
        #[serde(rename = "p")]
        price: f64,
        #[serde(rename = "z")]
        size: f64,
        /// Epoch seconds with a fraction.
        #[serde(rename = "t")]
        time: f64,
    },
    /// A minute bar.
    #[serde(rename = "market.bar")]
    Bar {
        #[serde(rename = "s")]
        symbol: String,
        #[serde(rename = "t")]
        time: i64,
        #[serde(rename = "o")]
        open: f64,
        #[serde(rename = "h")]
        high: f64,
        #[serde(rename = "l")]
        low: f64,
        #[serde(rename = "c")]
        close: f64,
        #[serde(rename = "v")]
        volume: f64,
    },
    #[serde(rename = "market.snapshot")]
    Snapshot(Snapshot),
    #[serde(rename = "market.movers")]
    Movers { day: Vec<Mover>, m15: Vec<Mover>, volume: Vec<Active> },
    #[serde(rename = "paper.account")]
    Account(PaperAccount),
    #[serde(rename = "paper.positions")]
    Positions { list: Vec<PaperPosition> },
    #[serde(rename = "paper.orders")]
    Orders { list: Vec<PaperOrder> },
    /// The stream's state: off, live, error and the like.
    #[serde(rename = "market.stream")]
    Stream {
        state: String,
        detail: String,
        /// It is the demo's played session.
        #[serde(default)]
        demo: bool,
    },
    /// The demo session's first minute, epoch seconds.
    #[serde(rename = "market.session")]
    Session { from: i64 },
    /// The symbols now streamed.
    #[serde(rename = "market.realtime")]
    Realtime { symbols: Vec<String> },
    #[serde(rename = "log.error")]
    Error { what: String, detail: String },
}

/// A symbol's day so far.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Snapshot {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "px")]
    pub price: Option<f64>,
    #[serde(rename = "prev")]
    pub previous_close: Option<f64>,
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    #[serde(rename = "vol")]
    pub volume: Option<f64>,
    #[serde(rename = "prev_vol")]
    pub previous_volume: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bid: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<f64>,
    /// The last trade's time, epoch seconds.
    #[serde(rename = "t", default, skip_serializing_if = "Option::is_none")]
    pub time: Option<i64>,
}

/// A gainer: the change as a fraction and the price.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Mover {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "chg")]
    pub change: Option<f64>,
    #[serde(rename = "px")]
    pub price: Option<f64>,
}

/// One of the most traded: the volume, and the count of trades from Alpaca.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Active {
    #[serde(rename = "s")]
    pub symbol: String,
    #[serde(rename = "v")]
    pub volume: f64,
    #[serde(rename = "n", default, skip_serializing_if = "Option::is_none")]
    pub trades: Option<f64>,
}
