//! The agent runtime: LLM functions run as processes, the way an OS and BEAM run them.
//!
//! - [`Runtime`]: the process table. A process has a [`Pid`], a name, a quota group, a
//!   [`Priority`], a [`ProcState`] and a parent; short processes make one `lfn` call, long
//!   ones loop (a watcher on a symbol). [`Runtime::ps`] is the `/proc` view.
//! - [`Ctx`]: what a process holds, its syscalls: `llm` (a function call through the quota,
//!   the scheduler and the `lfn` runner), `bars` as of the world's clock, `send` and `recv`,
//!   `sleep`, `spawn`, `propose_order` (only with the capability). Signals are seen at
//!   syscall points, never in the middle of a model call.
//! - [`quota`]: per group, like cgroups: tokens a minute, dollars a day, calls in flight,
//!   wall time. The worst case is reserved before a call and the rest refunded; a reserve
//!   that does not fit is refused with no network call.
//! - [`gate`]: the model calls in flight, granted by priority (a trading agent before a
//!   batch study), in order of arrival within a priority.
//! - [`supervisor`]: OTP-style restarts; too many crashes in a period stop the tree with an
//!   alarm.
//! - [`clock`]: the one clock of a runtime: live, replayed at a speed (held while a model
//!   call is in flight), or fast on tokio's paused clock.
//! - [`world`]: the bars a process sees as of the clock; L4 swaps it for seeded worlds.
//! - [`journal`]: every event in SQLite, each call with its request, answer, cost and time;
//!   a run replays exactly from it; research steps cached by the hash of their inputs.
//! - [`memory`]: facts in SQLite, bitemporal (true when, known when), in scopes with
//!   rights, recalled by meaning; every change journaled, so memory rebuilds from a run.
//!   The syscalls `remember`, `recall`, `facts` and `forget` need the memory capability.
//! - [`boundary`]: answers enter a strategy only at a bar's boundary, in (answer time, call
//!   id) order, so a replay sees them in the same order as the live run.
//!
//! One crate, two hosts: `norsty run` in the foreground, later the Terminal. No daemon, so
//! closing the host stops its agents.

pub mod boundary;
pub mod clock;
pub mod ctx;
pub mod gate;
pub mod journal;
pub mod mcp_client;
pub mod memory;
pub mod quota;
pub mod runtime;
pub mod supervisor;
pub mod world;

use serde::{Deserialize, Serialize};

pub use ctx::Ctx;
pub use runtime::{Event, ProcInfo, Runtime, Spawn};

/// A process id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Pid(pub u64);

impl std::fmt::Display for Pid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Who goes first when model calls queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    /// A study over history.
    Batch,
    /// The user waiting on an answer.
    Interactive,
    /// An agent holding or watching a position.
    Trading,
}

/// What a process is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcState {
    Runnable,
    /// Queued for or inside a model call.
    WaitingModel,
    Sleeping,
    /// Waiting on its mailbox.
    Blocked,
    /// Stopped by a signal until `Cont`.
    Stopped,
    Exited(Exit),
}

/// How a process ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exit {
    Normal,
    Killed,
    Terminated,
    Crashed(String),
}

/// A signal to a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    /// End now, at the next syscall point (the kill switch).
    Kill,
    /// Pause at the next syscall point.
    Stop,
    /// Go on after a stop.
    Cont,
    /// Wind down: the process sees it ([`Ctx::terminating`]) and closes gently; syscalls
    /// that start new work are refused.
    Term,
}

impl Signal {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "kill" => Some(Self::Kill),
            "stop" => Some(Self::Stop),
            "cont" => Some(Self::Cont),
            "term" => Some(Self::Term),
            _ => None,
        }
    }
}

/// Why a syscall failed.
#[derive(Debug, thiserror::Error)]
pub enum SysError {
    #[error("killed")]
    Killed,
    #[error("terminating: no new work")]
    Terminating,
    #[error("quota: {0}")]
    Quota(#[from] quota::Refused),
    #[error("no capability {0:?}")]
    NoCapability(norsty_lfn::Capability),
    #[error("no process {0}")]
    NoProcess(Pid),
    #[error("lfn: {0}")]
    Lfn(#[from] norsty_lfn::LfnError),
    #[error("world: {0}")]
    World(String),
    #[error("{0}")]
    Memory(#[from] memory::MemoryError),
    #[error("the runtime has no memory")]
    NoMemory,
    #[error("no MCP server {0} is allowed")]
    NoServer(String),
    #[error("MCP: {0}")]
    Tool(String),
    #[error(
        "a live model call at the fast pace: only cached answers and simulated models run in virtual time"
    )]
    LiveInFastTime,
    #[error(
        "an MCP tool on history: tools answer as of the real now, so a run on history may not call them"
    )]
    ToolOnHistory,
}
