//! The arguments of the research and runtime tools Claude calls over MCP and the Terminal
//! may call over `serve`. Their doc comments are the descriptions MCP shows, so the input
//! schemas come from these types (A4). The answers are still JSON values (`serde_json::Value`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Read a Point & Figure chart of a symbol from the local store in the order of du Plessis'
/// chapter 11.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ReadingArgs {
    pub symbol: String,
    /// Box in percent (log scale), default 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_pct: Option<f64>,
    /// Default 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reversal: Option<i64>,
    /// close (default), hl, lh or ohlc.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// 1d (default) or an intraday timeframe the store holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tf: Option<String>,
    /// YYYY-MM-DD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// A benchmark (such as SPY): the reading then carries the chart of the symbol's
    /// relative strength against it, read the same way (chapter 7), on daily closes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub benchmark: Option<String>,
}

/// Divide symbols into buy, buy-watch, sell, sell-watch and neither lists (chapter 12).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScanArgs {
    pub symbols: Vec<String>,
    /// Default 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reversal: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tf: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// Which steps of a trace to return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TraceSteps {
    /// Steps that changed the target or carry a reason.
    #[default]
    Decisions,
    All,
}

/// Run a registered strategy over one symbol's daily history and return its trace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TraceArgs {
    /// A name from strategies/ (pnf_trend).
    pub strategy: String,
    pub symbol: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_pct: Option<f64>,
    /// YYYY-MM-DD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default)]
    pub only: TraceSteps,
}

/// The decision of a strategy on a symbol on or before a date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExplainArgs {
    pub strategy: String,
    pub symbol: String,
    /// YYYY-MM-DD.
    pub date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_pct: Option<f64>,
}

/// What a spawned host runs; none of these sends or proposes an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Spawnable {
    Read,
    Watch,
    Research,
    Analyse,
    Shadow,
}

impl Spawnable {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Watch => "watch",
            Self::Research => "research",
            Self::Analyse => "analyse",
            Self::Shadow => "shadow",
        }
    }
}

/// Start a host of agents in the background (one host at a time).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SpawnArgs {
    pub what: Spawnable,
    #[serde(default)]
    pub symbols: Vec<String>,
    /// For analyse and shadow, default pnf_trend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<String>,
    /// Run on a local model: 4b, 1.7b or 8b.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<String>,
    /// Seconds between a watcher's looks, default 60.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<u64>,
}

/// Send a signal to a process of the running host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KillArgs {
    pub pid: u64,
    /// kill (default), term, stop or cont.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
}

/// A run's events in order; filter by kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JournalShowArgs {
    pub run: String,
    /// Only events of this kind: call, memory, state, spawned, signalled, alarm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Default 200.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// The agents' facts known and true at a moment (now by default).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct MemoryFactsArgs {
    /// group:watch (default), group:research, shared:NAME.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of_ms: Option<i64>,
}

/// The agents' facts nearest in meaning to a text, as of now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MemoryRecallArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub text: String,
}

/// A program's text in Norsty Lisp (S-expressions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SourceArgs {
    /// The program's text (S-expressions).
    pub source: String,
}

/// Runs a program on the top 100 symbols over the agents' period (2016-2023; nothing later
/// is reachable).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SimulateArgs {
    /// The program's text (S-expressions).
    pub source: String,
    /// YYYY-MM-DD, default 2016-01-01.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// YYYY-MM-DD, at most 2024-01-01 (excluded).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

/// A symbol's daily P&F chart as of a day before 2024 as its token string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SequenceArgs {
    pub symbol: String,
    /// YYYY-MM-DD, before 2024-01-01.
    pub as_of: String,
    /// Default 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_pct: Option<f64>,
    /// Default 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reversal: Option<i64>,
    /// Only the last N columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<u64>,
}

/// A program by name, its latest version unless one is named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProgramArgs {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
}

/// Keeps a new program version with its author and thesis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SubmitArgs {
    /// The program's text (S-expressions).
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thesis: Option<String>,
}
