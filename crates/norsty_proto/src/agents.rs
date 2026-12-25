//! The agents as the Terminal and Claude read them: what each is and did, its results, and
//! the running host's process table.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `agents.roster`: the agents with what each did and its state on the running host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Roster {
    pub agents: Vec<Agent>,
}

/// One agent and what it did across the journal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Agent {
    /// `study`, `watch` or `trade`.
    pub name: String,
    pub description: String,
    /// The command that starts it.
    pub start: String,
    /// What `runtime.spawn` starts it as, when the Terminal may start it.
    #[serde(default)]
    pub spawn: Option<crate::tools::Spawnable>,
    /// Its first live process's state, `stopped` without one.
    pub state: String,
    /// Its live processes on the host.
    pub pids: Vec<u64>,
    pub runs: u64,
    pub calls: u64,
    /// What its model calls cost in all, and since the New York midnight.
    pub usd: f64,
    pub usd_today: f64,
    pub last_ms: Option<i64>,
}

impl Agent {
    /// A process of it runs on the host now.
    #[must_use]
    pub const fn active(&self) -> bool {
        !self.pids.is_empty()
    }
}

/// `agents.results`: what the agents found, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Results {
    pub results: Vec<AgentResult>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentResult {
    /// When it was found, epoch milliseconds.
    pub at_ms: i64,
    /// `study` or `watch`.
    pub agent: String,
    /// What it is about: a strategy or a symbol.
    pub subject: String,
    /// The finding in one line.
    pub text: String,
    /// Everything the agent's functions answered, by name.
    pub detail: Value,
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

/// Whether it works by itself or answers a typed question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    /// A process with a goal, tools and memory: it decides what to do next.
    Agent,
    /// A model call with the signature of a Rust function.
    Function,
}

/// A function agent in the list: `fn name(input) -> output`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FunctionRow {
    pub name: String,
    pub about: String,
    pub input: String,
    pub output: String,
    /// Answers kept, and what they cost.
    pub answers: u64,
    pub usd: f64,
}

/// What the user set for an agent; `None` and an empty text keep its own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentSettings {
    /// The user's words to it, added to its prompts.
    #[serde(default)]
    pub instructions: String,
    /// Dollars a day.
    #[serde(default)]
    pub usd_per_day: Option<f64>,
    /// Model calls at once.
    #[serde(default)]
    pub in_flight: Option<u32>,
    /// Seconds between its looks.
    #[serde(default)]
    pub every: Option<u64>,
}

/// `agents.set`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SetArgs {
    pub name: String,
    pub settings: AgentSettings,
}

/// One thing an agent does, in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Step {
    pub what: String,
    /// The function agent it calls for it; `None` for plain code.
    pub function: Option<String>,
}

/// A strategy an agent or a function works with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Link {
    pub name: String,
    /// What for.
    pub why: String,
}

/// A model call it made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CallRow {
    pub at_ms: i64,
    pub function: String,
    pub model: String,
    pub usd: f64,
    pub ms: u64,
    pub tokens: u64,
    pub input: Value,
    /// `None` when it failed.
    pub output: Option<Value>,
}

/// A run it took part in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RunRow {
    pub run: String,
    pub started_ms: i64,
    pub ended_ms: Option<i64>,
    pub what: Value,
    pub calls: u64,
}

/// `agents.detail`: everything there is to read about an agent or a function agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Detail {
    pub name: String,
    pub kind: AgentKind,
    pub about: String,
    pub steps: Vec<Step>,
    /// What it may use; empty for a function, which has no tools.
    pub capabilities: Vec<String>,
    /// What it never does, in words.
    pub never: Vec<String>,
    /// Its fixed limits by name.
    pub limits: Vec<(String, String)>,
    pub settings: AgentSettings,
    /// Which of the settings it takes: `usd_per_day`, `in_flight`, `every`.
    pub takes: Vec<String>,
    pub strategies: Vec<Link>,
    /// The agents that call it (a function's).
    pub callers: Vec<Link>,
    /// The newest first.
    pub calls: Vec<CallRow>,
    pub runs: Vec<RunRow>,
    pub function: Option<FunctionCard>,
}

/// What only a function agent has.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FunctionCard {
    pub input: String,
    pub output: String,
    pub input_schema: Value,
    pub output_schema: Value,
    pub prompt: String,
    pub version: u32,
    pub model: String,
    /// Its input carries text from the network.
    pub untrusted: bool,
    /// The cases it is examined on.
    pub golden: Vec<String>,
}
