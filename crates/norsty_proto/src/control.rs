//! What changes something: a signal to an agent, the kill switch, a key. Each method here has
//! its rights tier in `serve` (A4): signals are `control`; the kill switch and the keys are
//! the Terminal's only, never MCP's.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A signal queued for a process of the running host (applied within a second).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Signalled {
    pub pid: u64,
    /// kill, term, stop or cont.
    pub signal: String,
}

/// The accounts the kill switch halted, each with the reason it now carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Halted {
    pub accounts: Vec<AccountHalt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AccountHalt {
    pub account: String,
    pub reason: Option<String>,
    /// The unfilled purchases cancelled at the broker.
    pub cancelled: usize,
    /// Why not all could be; the trading agent tries again at its every look.
    pub problem: Option<String>,
}

/// The accounts resumed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Resumed {
    pub accounts: Vec<String>,
}
