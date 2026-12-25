//! The runtime's tools, which Claude calls over MCP and the Terminal over `serve`. The doc
//! comments are the descriptions MCP shows.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a spawned host runs; none of these sends or proposes an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Spawnable {
    Watch,
    Study,
}

impl Spawnable {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Watch => "watch",
            Self::Study => "study",
        }
    }
}

/// Start a host of agents in the background (one host at a time).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SpawnArgs {
    pub what: Spawnable,
    #[serde(default)]
    pub symbols: Vec<String>,
    /// For study: a name of `strategies.list`, default momentum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<String>,
    /// For study: the group's size, default 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<usize>,
    /// Seconds between a watcher's looks, default 60.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<u64>,
}

/// The host that was started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Spawned {
    pub host_pid: u32,
    /// The file its output goes to.
    pub log: String,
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
    /// Only events of this kind: call, state, spawned, signalled, alarm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Default 200.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}
