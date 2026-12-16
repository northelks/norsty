//! Errors as one shape for every channel: today a one-shot call gives the last line of
//! stderr, the feed `{k: "error"}` and MCP `isError` content; `serve` (A3) gives these.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What kind of failure, so a client can act on it without reading the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// No such symbol, program, run or file.
    NotFound,
    /// An argument the method cannot take.
    BadArgument,
    /// The call needs the user's Alpaca keys and there are none.
    NoKeys,
    /// The network or a remote service failed.
    Network,
    /// Refused by a rule: a rights tier, the kill switch, the held-out period.
    Refused,
    /// The client cancelled the call; what was done before stays done.
    Cancelled,
    /// A defect on our side.
    Internal,
}

/// An error with its kind and a message for people.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
}

impl Error {
    #[must_use]
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.message)
    }
}

impl std::error::Error for Error {}
