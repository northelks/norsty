//! The market feed: its commands (`serve`'s `market.*` calls) and its events (`serve`'s
//! notifications, A3), one JSON object each.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A command line; one line may carry several.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Command {
    /// The symbols to stream trades and bars for (the whole set, not a change).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realtime: Option<Vec<String>>,
    /// One snapshot each, now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshots: Option<Vec<String>>,
    /// The day's movers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movers: Option<bool>,
}

/// An event line, tagged by `k`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "k")]
pub enum Event {
    /// A trade.
    #[serde(rename = "t")]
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
    #[serde(rename = "b")]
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
    #[serde(rename = "snap")]
    Snapshot(Snapshot),
    #[serde(rename = "movers")]
    Movers { day: Vec<Mover>, m15: Vec<Mover>, volume: Vec<Active> },
    /// The paper account, as Alpaca gives it (numbers as strings).
    #[serde(rename = "account")]
    Account { account: Value },
    #[serde(rename = "positions")]
    Positions { list: Vec<Value> },
    #[serde(rename = "orders")]
    Orders { list: Vec<Value> },
    /// The stream's state: off, live, error and the like.
    #[serde(rename = "stream")]
    Stream {
        state: String,
        detail: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        demo: Option<bool>,
    },
    /// The demo session's first minute, epoch seconds.
    #[serde(rename = "session")]
    Session { from: i64 },
    /// The symbols now streamed.
    #[serde(rename = "realtime")]
    Realtime { symbols: Vec<String> },
    #[serde(rename = "error")]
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
    /// The last trade's time: epoch seconds in the demo, RFC 3339 from Alpaca.
    #[serde(rename = "t", default, skip_serializing_if = "Option::is_none")]
    pub time: Option<SnapshotTime>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SnapshotTime {
    Seconds(i64),
    Text(String),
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
