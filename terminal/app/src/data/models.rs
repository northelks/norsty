//! What the terminal shows, as plain data. The fields follow the `/v1` routes that
//! `services/api_service.dart` uses, so `ApiSource` can fill the same structs later.

pub use norsty_ui::{Bar, Tf};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Symbol {
    pub s: String,
    pub name: String,
    pub exchange: String,
    pub sector: String,
    pub etf: bool,
    pub beta: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Quote {
    pub s: String,
    pub px: f64,
    pub prev: f64,
    pub open: f64,
    pub bid: f64,
    pub ask: f64,
    pub high: f64,
    pub low: f64,
    pub volume: f64,
    /// Relative volume against the 20-day average at this time of day.
    pub rvol: f64,
    pub iv_rank: i32,
    /// The last few minutes of prices, for sparklines.
    pub spark: Vec<f64>,
    pub stale: bool,
    pub t: i64,
}

impl Quote {
    pub fn chg(&self) -> f64 {
        if self.prev == 0.0 { 0.0 } else { self.px / self.prev - 1.0 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchList {
    pub name: String,
    pub auto: bool,
    /// For automatic lists: the rule that fills them.
    pub rule: String,
    pub symbols: Vec<String>,
    /// Trading lists: what we mean to do with each symbol.
    pub intent: Vec<(String, String)>,
    /// The first `live` symbols are on the stream (at most 30); the rest are updated when
    /// opened.
    #[serde(default)]
    pub live: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    pub s: String,
    pub qty: i64,
    pub avg: f64,
    pub stop: f64,
    pub target: f64,
    pub by: String,
    /// When the shares held now were first bought (or sold short), by the account's filled
    /// orders; `None` when the opening is older than the orders the broker reported.
    pub opened: Option<i64>,
    pub strategy: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Buy,
    Sell,
}

impl Side {
    pub fn label(self) -> &'static str {
        match self {
            Side::Buy => "BUY",
            Side::Sell => "SELL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderKind {
    Market,
    Limit,
    Stop,
    StopLimit,
    Bracket,
    Trailing,
}

impl OrderKind {
    pub fn label(self) -> &'static str {
        match self {
            OrderKind::Market => "MKT",
            OrderKind::Limit => "LMT",
            OrderKind::Stop => "STP",
            OrderKind::StopLimit => "STP LMT",
            OrderKind::Bracket => "BRACKET",
            OrderKind::Trailing => "TRAIL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderStatus {
    Working,
    Approval,
    Filled,
    Cancelled,
    Rejected,
}

impl OrderStatus {
    pub fn label(self) -> &'static str {
        match self {
            OrderStatus::Working => "WORKING",
            OrderStatus::Approval => "APPROVAL",
            OrderStatus::Filled => "FILLED",
            OrderStatus::Cancelled => "CANCELLED",
            OrderStatus::Rejected => "REJECTED",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Order {
    pub id: String,
    pub s: String,
    pub side: Side,
    pub kind: OrderKind,
    pub qty: i64,
    pub px: f64,
    pub stop: Option<f64>,
    pub target: Option<f64>,
    pub by: String,
    pub status: OrderStatus,
    pub placed: i64,
    pub filled_at: Option<i64>,
    pub fill_px: Option<f64>,
    pub note: String,
    /// The steps of the order's path: (time, step, detail).
    pub path: Vec<(i64, String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogLine {
    pub t: i64,
    pub level: Level,
    pub target: String,
    pub job: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteKind {
    Approval,
    Fill,
    Risk,
    Signal,
    System,
    Report,
}

impl NoteKind {
    pub fn label(self) -> &'static str {
        match self {
            NoteKind::Approval => "APPROVAL",
            NoteKind::Fill => "FILL",
            NoteKind::Risk => "RISK",
            NoteKind::Signal => "SIGNAL",
            NoteKind::System => "SYSTEM",
            NoteKind::Report => "REPORT",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    pub id: u64,
    pub t: i64,
    pub kind: NoteKind,
    pub title: String,
    pub body: String,
    pub read: bool,
    pub symbol: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct News {
    pub id: u64,
    pub t: i64,
    pub symbols: Vec<String>,
    pub source: String,
    pub headline: String,
    pub body: String,
    pub sentiment: f64,
    pub kind: String,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub equity: f64,
    pub cash: f64,
    pub buying_power: f64,
    pub day_pl: f64,
    pub open_pl: f64,
    pub gross: f64,
}
