//! The model backends: what a function's call finally goes to.
//!
//! - [`api`]: a thin client of the Claude Messages API (raw HTTP on reqwest: there is no
//!   official Rust SDK), with the server-side refusal fallback on by default.
//! - [`cli`]: the `claude -p` backend (the subscription), the same request and answer.
//! - [`cost`]: what a call cost, from its usage and the price table.
//!
//! The cache, the call log, budgets and replay are the rest of this crate's.

pub mod api;
pub mod cli;
pub mod cost;

use serde::{Deserialize, Serialize};

/// The default model (the current Opus); cheap tasks lower the effort, not the model.
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";

/// A request in the shape the Messages API takes (only the fields used here).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub model: String,
    pub max_tokens: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    pub messages: Vec<Message>,
    /// `low`, `medium`, `high`, `xhigh`, `max` (sent as `output_config.effort`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// A JSON schema the answer must follow (`output_config.format`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<serde_json::Value>,
    /// What the call is for (log and router; not sent).
    #[serde(default)]
    pub task: String,
    /// A Lark grammar the answer's text follows (plain text, not JSON): local models decode
    /// under it; Claude reads it in the prompt. Not sent to the API.
    #[serde(default, skip_serializing)]
    pub grammar: Option<String>,
    /// AF9: deterministic sampling with this seed (temperature 0, the top token only), for
    /// local models that honour it; the Messages API takes no sampling fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub content: String,
}

impl Request {
    pub fn new(task: &str, prompt: &str) -> Self {
        Self {
            model: DEFAULT_MODEL.into(),
            max_tokens: 16_000,
            system: None,
            messages: vec![Message { role: "user".into(), content: prompt.into() }],
            effort: None,
            schema: None,
            task: task.into(),
            grammar: None,
            seed: None,
        }
    }

    /// A stable key of what is asked (cassettes, caches): everything but the task label.
    pub fn key(&self) -> String {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            o.remove("task");
        }
        blake3::hash(v.to_string().as_bytes()).to_hex()[..20].to_string()
    }
}

/// The tokens of a call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
}

/// An answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub text: String,
    /// The model that answered (after a fallback, the fallback model).
    pub model: String,
    pub stop_reason: String,
    pub usage: Usage,
    pub usd: f64,
    /// `api`, `cli`, `local`, `cassette`.
    pub backend: String,
    pub ms: u64,
}

/// What went wrong.
#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("not configured: {0}")]
    NotConfigured(String),
    #[error("{status}: {message}")]
    Http { status: u16, message: String },
    #[error("network: {0}")]
    Network(String),
    #[error("refused: {0}")]
    Refused(String),
    #[error("no recorded answer for {0} (cassette in replay mode)")]
    NotRecorded(String),
}

/// Something that answers requests.
pub trait Backend: Send + Sync {
    fn call(&self, req: &Request) -> Result<Reply, LlmError>;
    fn name(&self) -> &'static str;
}
