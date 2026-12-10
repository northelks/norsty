//! What the terminal shows, as plain data. The fields follow the `/v1` routes that
//! `services/api_service.dart` uses, so `ApiSource` can fill the same structs later.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Bar {
    /// Bar start, epoch seconds.
    pub t: i64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tf {
    M1,
    M5,
    M15,
    M30,
    H1,
    H4,
    D1,
    W1,
}

impl Tf {
    pub const ALL: [Tf; 8] = [Tf::M1, Tf::M5, Tf::M15, Tf::M30, Tf::H1, Tf::H4, Tf::D1, Tf::W1];
    pub fn label(self) -> &'static str {
        match self {
            Tf::M1 => "1M",
            Tf::M5 => "5M",
            Tf::M15 => "15M",
            Tf::M30 => "30M",
            Tf::H1 => "1H",
            Tf::H4 => "4H",
            Tf::D1 => "1D",
            Tf::W1 => "1W",
        }
    }
    pub fn minutes(self) -> i64 {
        match self {
            Tf::M1 => 1,
            Tf::M5 => 5,
            Tf::M15 => 15,
            Tf::M30 => 30,
            Tf::H1 => 60,
            Tf::H4 => 240,
            Tf::D1 => 1440,
            Tf::W1 => 7 * 1440,
        }
    }
    pub fn intraday(self) -> bool {
        self.minutes() < 1440
    }
    pub fn parse(s: &str) -> Option<Tf> {
        Tf::ALL.into_iter().find(|t| t.label().eq_ignore_ascii_case(s))
    }
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
/// Where orders go. The Market is live only (TT2): history runs live in the Lab.
/// Two modes (plan 7.1): Emu or Live; `Paper` is Emu with the box "also send to Alpaca
/// paper" on (fills and P&L still from the emulator; paper checks the broker link).
pub enum Venue {
    Emu,
    Paper,
    Live,
}

impl Venue {
    /// The two modes of the switch (the paper box is a toggle on Emu).
    pub const ALL: [Venue; 2] = [Venue::Emu, Venue::Live];
    pub fn label(self) -> &'static str {
        match self {
            Venue::Emu => "EMU",
            Venue::Paper => "EMU+PAPER",
            Venue::Live => "LIVE",
        }
    }
    pub fn ledger(self) -> &'static str {
        match self {
            Venue::Emu => "norsty_emu",
            Venue::Paper => "norsty_emu + alpaca paper",
            Venue::Live => "alpaca live",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    pub s: String,
    pub qty: i64,
    pub avg: f64,
    pub stop: f64,
    pub target: f64,
    pub by: String,
    pub opened: i64,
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
    pub const ALL: [OrderKind; 6] = [
        OrderKind::Market,
        OrderKind::Limit,
        OrderKind::Stop,
        OrderKind::StopLimit,
        OrderKind::Bracket,
        OrderKind::Trailing,
    ];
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
    pub venue: Venue,
    /// The steps of the order's path: (time, step, detail).
    pub path: Vec<(i64, String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trade {
    pub s: String,
    pub side: Side,
    pub qty: i64,
    pub entry: f64,
    pub exit: f64,
    pub opened: i64,
    pub closed: i64,
    pub by: String,
    pub strategy: String,
    pub fees: f64,
}

impl Trade {
    pub fn pl(&self) -> f64 {
        let d =
            if self.side == Side::Buy { self.exit - self.entry } else { self.entry - self.exit };
        d * self.qty as f64 - self.fees
    }
    pub fn ret(&self) -> f64 {
        let d = if self.side == Side::Buy {
            self.exit / self.entry - 1.0
        } else {
            1.0 - self.exit / self.entry
        };
        d
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Trader,
    Analyst,
    Reader,
    Guard,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Role::Trader => "TRADER",
            Role::Analyst => "ANALYST",
            Role::Reader => "READER",
            Role::Guard => "GUARD",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentState {
    Working,
    Waiting,
    Idle,
    Error,
    Approval,
}

impl AgentState {
    pub fn label(self) -> &'static str {
        match self {
            AgentState::Working => "WORKING",
            AgentState::Waiting => "WAITING",
            AgentState::Idle => "IDLE",
            AgentState::Error => "ERROR",
            AgentState::Approval => "APPROVAL",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    pub name: String,
    pub role: Role,
    pub state: AgentState,
    pub on: String,
    pub model: String,
    pub access: String,
    pub runs: i64,
    pub spent_today: f64,
    pub budget: f64,
    pub thought: String,
    pub description: String,
    pub strategy: Option<String>,
    pub skills: Vec<String>,
    /// Activity per hour of the last day (sparkline).
    pub activity: Vec<f64>,
    pub unread: usize,
    /// The agent's journal: (time, kind, text).
    pub journal: Vec<(i64, String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Advice {
    pub id: String,
    pub s: String,
    pub by: String,
    pub t: i64,
    pub stance: String,
    pub text: String,
    pub confidence: f64,
    pub level: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Strategy {
    pub name: String,
    pub file: String,
    pub source: String,
    pub kind: String,
    pub versions: Vec<Version>,
    pub ret: f64,
    pub sharpe: f64,
    pub trades: i64,
    pub win: f64,
    pub max_dd: f64,
    pub state: String,
    pub params: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    pub n: u32,
    pub hash: String,
    pub stage: String,
    pub t: i64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub strategy: String,
    pub version: u32,
    pub venue: Venue,
    pub kind: String,
    pub state: String,
    pub started: i64,
    pub took_s: f64,
    pub symbols: usize,
    pub trades: i64,
    pub ret: f64,
    pub sharpe: f64,
    pub max_dd: f64,
    pub pf: f64,
    pub bh: f64,
    pub warnings: Vec<String>,
    pub equity: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub state: String,
    pub schedule: String,
    pub last: i64,
    pub next: i64,
    pub took_s: f64,
    pub progress: f64,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Health {
    pub name: String,
    pub ok: bool,
    pub detail: String,
    pub latency_ms: f64,
    pub last: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmCall {
    pub t: i64,
    pub agent: String,
    pub model: String,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost: f64,
    pub took_ms: f64,
    pub ok: bool,
    pub purpose: String,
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
pub struct Event {
    pub t: i64,
    pub kind: String,
    pub by: String,
    pub text: String,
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
pub struct CalEvent {
    pub day: i64,
    pub time: String,
    pub kind: String,
    pub s: Option<String>,
    pub title: String,
    pub detail: String,
    pub importance: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub equity: f64,
    pub cash: f64,
    pub buying_power: f64,
    pub day_pl: f64,
    pub open_pl: f64,
    pub gross: f64,
    pub history: Vec<(i64, f64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Knowledge {
    pub path: String,
    pub title: String,
    pub kind: String,
    pub body: String,
    pub agents: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Limits {
    pub per_order: f64,
    pub per_position: f64,
    pub day_loss: f64,
    pub max_positions: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { per_order: 25_000.0, per_position: 40_000.0, day_loss: 4_000.0, max_positions: 12 }
    }
}
