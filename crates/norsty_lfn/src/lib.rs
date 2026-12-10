//! LLM functions (`lfn`): Rust functions with typed input and output whose body is one
//! narrow model call, doing one thing as a written function does.
//!
//! - [`Lfn`]: the function itself: its [`Manifest`] (name, version, model class, the tools
//!   it may call, its budget, whether its input carries untrusted text) and its prompt.
//!   The output type derives a JSON Schema (`schemars`) that goes to the model.
//! - [`runner::Runner`]: calls a function: picks the model by class, checks the answer
//!   against the type and the function's own check, retries a bad answer a set number of
//!   times, enforces the budget, caches and logs every call.
//! - [`cache::Cache`]: answers kept by (function version, model, input hash); in
//!   [`cache::Mode::Replay`] a run on history is deterministic and free, and a question the
//!   cache does not hold is an error, so a replay learns nothing the live run did not know.
//! - [`golden`]: golden cases per function; only a function that passes them can be pinned
//!   ([`golden::Pinned`]) and handed to a strategy.
//! - [`model`]: the models a runner picks from: Claude through the `claude` CLI on the
//!   user's subscription, and a scripted model for tests.
//! - [`backend`]: the requests, answers and errors of a model call, the `claude -p` and
//!   Messages API clients, and the price table.

pub mod backend;
pub mod cache;
pub mod golden;
pub mod model;
pub mod runner;

use std::time::Duration;

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub use runner::{Called, Runner};

/// Which kind of model a function needs; the runner maps a class to a backend, so the same
/// function runs locally and on Claude.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelClass {
    /// A small model on this machine (L6).
    Local,
    /// A quick, cheap model.
    Fast,
    /// The strongest model.
    Smart,
}

impl ModelClass {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Fast => "fast",
            Self::Smart => "smart",
        }
    }
}

/// A tool a function may call (granted by its manifest, enforced by the runtime).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// Bars as of the call's bar.
    Bars,
    /// The shape and news search as of the call's bar.
    Search,
    /// The agent's memory.
    Memory,
    /// Proposing an order through the order path's limits.
    ProposeOrder,
    /// Calling tools of the MCP servers the host allows.
    McpTool,
}

/// Whether a function's input carries text from the network (news, filings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputTrust {
    /// Built by our code from our data.
    Trusted,
    /// Carries fetched text: the function may hold no capabilities.
    Untrusted,
}

/// What one call of a function may spend, retries included.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Budget {
    /// The most output tokens of one attempt.
    pub output_tokens: u32,
    /// The most dollars of the call (a subscription call reports what it would cost; the
    /// `claude` CLI adds its own system prompt, about $0.2 a call on the Smart model). A
    /// bad answer is not asked again once this is spent; a valid one is kept even when it
    /// ran over, since it is paid for.
    pub usd: f64,
    /// The most wall time of the call.
    #[serde(with = "millis")]
    pub wall: Duration,
}

mod millis {
    use std::time::Duration;

    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(d: &Duration, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u64(u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
        u64::deserialize(d).map(Duration::from_millis)
    }
}

/// A function's identity and limits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub name: &'static str,
    /// Raised whenever the prompt or the types change: the cache and pins are per version.
    pub version: u32,
    pub class: ModelClass,
    pub capabilities: Vec<Capability>,
    pub input: InputTrust,
    pub budget: Budget,
    /// How many times a bad answer is asked again before the call fails.
    pub retries: u8,
}

impl Manifest {
    /// `name@version`, the key of the cache, the log and pins.
    #[must_use]
    pub fn id(&self) -> String {
        format!("{}@{}", self.name, self.version)
    }

    /// The manifest's own rules: untrusted text never reaches a function with tools.
    pub fn validate(&self) -> Result<(), LfnError> {
        match self.input {
            InputTrust::Untrusted if !self.capabilities.is_empty() => {
                Err(LfnError::UntrustedWithTools(self.id()))
            }
            InputTrust::Untrusted | InputTrust::Trusted => Ok(()),
        }
    }
}

/// The text a function sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub system: String,
    pub user: String,
}

/// An LLM function.
pub trait Lfn: Send + Sync {
    type Input: Serialize + JsonSchema + Send + Sync;
    type Output: Serialize + DeserializeOwned + JsonSchema + Send;

    fn manifest(&self) -> Manifest;

    fn prompt(&self, input: &Self::Input) -> Prompt;

    /// Rules the type cannot say (a probability in 0..1, a label from the input); a broken
    /// rule is a bad answer and is asked again, with the reason (a compiler's errors, for a
    /// function that writes a program).
    fn check(&self, _input: &Self::Input, _output: &Self::Output) -> Result<(), String> {
        Ok(())
    }

    /// A function that answers in plain text under a grammar (a program in the DSL) rather
    /// than in JSON gives the grammar (Lark) here, and turns the text into its output in
    /// [`from_text`](Self::from_text). A local model then decodes under the grammar, so its
    /// answer cannot break the syntax.
    fn grammar(&self) -> Option<&'static str> {
        None
    }

    /// The output from a plain-text answer (only for functions with a [`grammar`](Self::grammar)).
    fn from_text(&self, _text: &str) -> Result<Self::Output, String> {
        Err("this function answers in JSON".to_owned())
    }
}

/// The JSON Schema of a function's output.
#[must_use]
pub fn output_schema<F: Lfn>() -> serde_json::Value {
    let mut schema = serde_json::to_value(schemars::schema_for!(F::Output)).unwrap_or_default();
    // The `claude` CLI's validator knows no draft 2020-12 meta-schema by URL.
    if let Some(o) = schema.as_object_mut() {
        o.remove("$schema");
    }
    schema
}

/// The JSON Schema of a function's input (the MCP tool's `inputSchema`).
#[must_use]
pub fn input_schema<F: Lfn>() -> serde_json::Value {
    let mut schema = serde_json::to_value(schemars::schema_for!(F::Input)).unwrap_or_default();
    if let Some(o) = schema.as_object_mut() {
        o.remove("$schema");
    }
    schema
}

/// What went wrong with a call.
#[derive(Debug, thiserror::Error)]
pub enum LfnError {
    #[error("{0}: untrusted input and tools in one function")]
    UntrustedWithTools(String),
    #[error("no model for the class {0}")]
    NoModel(&'static str),
    #[error("{function}: no cached answer for this input (replay)")]
    NotCached { function: String, key: String },
    #[error("{function}: {attempts} answers broke the schema or the check, the last: {reason}")]
    BadAnswer { function: String, attempts: u32, reason: String },
    #[error("{function}: over its budget: {what}")]
    OverBudget { function: String, what: String },
    #[error("model: {0}")]
    Model(#[from] crate::backend::LlmError),
    #[error("look-ahead refused: {0}")]
    LookAhead(String),
    #[error("cache: {0}")]
    Cache(String),
    #[error("input: {0}")]
    Input(String),
    #[error("not pinned: {0}")]
    NotPinned(String),
}
