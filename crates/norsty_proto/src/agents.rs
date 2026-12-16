//! The agents' runtime as the Agents section reads it: `norsty data agents | log |
//! decisions | evals | memory`.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `agents.roster`: the agent kinds with what each did, the running host's process table,
/// the journal's last runs and the facts known now by scope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Roster {
    pub agents: Vec<Agent>,
    /// The running host's `ps`, when one runs.
    pub host: Option<HostTable>,
    pub runs: Vec<Run>,
    pub memory: BTreeMap<String, u64>,
}

/// One kind of agent and what it did across the journal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Agent {
    pub name: String,
    /// Its group: research, write, watch or trade.
    #[serde(rename = "type")]
    pub group: String,
    pub description: String,
    pub functions: Vec<String>,
    /// The command that starts it.
    pub start: String,
    /// What `runtime.spawn` starts it as, when the Terminal may start it (the rest are
    /// started by another agent or at a terminal).
    #[serde(default)]
    pub spawn: Option<crate::tools::Spawnable>,
    pub state: String,
    pub running: u64,
    pub runs: u64,
    pub calls: u64,
    pub tokens: u64,
    pub usd: f64,
    pub last_ms: Option<i64>,
    pub last: String,
    pub universe: Vec<String>,
}

impl Agent {
    /// A process of it runs on the host now.
    #[must_use]
    pub fn active(&self) -> bool {
        self.running > 0 || self.state == "running"
    }
}

/// One run of the journal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Run {
    pub run: String,
    pub started_ms: i64,
    pub ended_ms: Option<i64>,
    /// What was run (the host's arguments).
    pub what: Value,
    pub events: u64,
    pub calls: u64,
}

/// `agents.log`: what the agents did, newest first; with a symbol, only its rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Log {
    pub rows: Vec<LogRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LogRow {
    /// Epoch seconds, and the same in milliseconds.
    pub at: i64,
    pub at_ms: i64,
    pub run: String,
    pub pid: u64,
    pub agent: String,
    pub kind: String,
    pub symbol: Option<String>,
    pub title: String,
    pub text: String,
    pub function: Option<String>,
    pub model: Option<String>,
    pub tokens: Option<u64>,
    pub usd: Option<f64>,
    pub ms: Option<u64>,
    pub error: Option<String>,
}

/// `agents.evals`: the eval reports of `norsty eval`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Evals {
    pub evals: Vec<EvalReport>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EvalReport {
    pub file: String,
    pub report: Value,
}

/// `agents.memory`: the facts known now, every scope, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Memory {
    pub facts: Vec<Fact>,
}

/// A fact of the agents' memory, bitemporal: valid in the world from `valid_from`, known
/// to the agents from `known_from` (epoch ms).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Fact {
    pub id: u64,
    pub scope: String,
    pub subject: String,
    pub key: String,
    pub value: Value,
    pub text: String,
    pub valid_from: i64,
    pub valid_to: Option<i64>,
    pub known_from: i64,
    pub known_to: Option<i64>,
    /// The process that wrote it (`pid name`), or `rules` for consolidation.
    pub source: String,
}

/// `runtime.ps`: the process table the running host writes every second.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HostTable {
    /// The host's own OS process id.
    pub host: u32,
    /// The runtime's clock when written (epoch ms).
    pub at: i64,
    pub pace: Pace,
    /// What the host runs: `watch`, `research`, …
    pub what: String,
    /// When a replay stops (epoch ms).
    pub until_ms: Option<i64>,
    pub processes: Vec<Process>,
    pub quotas: Vec<QuotaUsage>,
}

/// How the runtime's time moves.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Pace {
    Live,
    /// Virtual seconds per wall second.
    Speed(f64),
    Fast,
}

/// One row of the host's `ps`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Process {
    pub pid: u64,
    pub parent: Option<u64>,
    pub name: String,
    /// Its quota group.
    pub group: String,
    pub priority: Priority,
    pub state: ProcessState,
    pub started_ms: i64,
    pub ended_ms: Option<i64>,
    pub calls: u64,
    /// Calls answered from the cache.
    pub cached: u64,
    pub tokens: u64,
    pub usd: f64,
}

/// Who goes first when model calls queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Batch,
    Interactive,
    Trading,
}

impl Priority {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Batch => "batch",
            Self::Interactive => "interactive",
            Self::Trading => "trading",
        }
    }
}

/// What a process is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProcessState {
    Runnable,
    /// Queued for or inside a model call.
    WaitingModel,
    Sleeping,
    /// Waiting on its mailbox.
    Blocked,
    /// Stopped by a signal until `cont`.
    Stopped,
    Exited(ProcessExit),
}

impl ProcessState {
    /// The state as one word, an exit with its kind (`exited: crashed`).
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Runnable => "runnable".to_owned(),
            Self::WaitingModel => "waiting_model".to_owned(),
            Self::Sleeping => "sleeping".to_owned(),
            Self::Blocked => "blocked".to_owned(),
            Self::Stopped => "stopped".to_owned(),
            Self::Exited(exit) => format!("exited: {}", exit.name()),
        }
    }

    #[must_use]
    pub const fn exited(&self) -> bool {
        matches!(self, Self::Exited(_))
    }
}

/// How a process ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProcessExit {
    Normal,
    Killed,
    Terminated,
    Crashed(String),
}

impl ProcessExit {
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Killed => "killed",
            Self::Terminated => "terminated",
            Self::Crashed(_) => "crashed",
        }
    }
}

/// A quota group's use now and its limits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QuotaUsage {
    pub group: String,
    pub limits: QuotaLimits,
    pub minute_tokens: u64,
    pub reserved_tokens: u64,
    pub day_usd: f64,
    pub reserved_usd: f64,
    pub in_flight: u32,
}

/// A group's limits; `None` is no limit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QuotaLimits {
    pub tokens_per_minute: Option<u64>,
    pub usd_per_day: Option<f64>,
    pub in_flight: Option<u32>,
}
