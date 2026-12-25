//! The `claude -p` backend: the same requests answered through the Claude Code CLI on the
//! user's subscription (the way the terminal has called the model since the first
//! rounds). `--output-format json` gives the text, the usage and the cost.

use std::process::{Command, Output};
use std::time::Instant;

use serde_json::Value;

use super::{Backend, LlmError, Reply, Request, Usage};

/// The CLI backend.
#[derive(Debug, Clone)]
pub struct Cli {
    pub exe: String,
}

impl Default for Cli {
    fn default() -> Self {
        Self { exe: "claude".into() }
    }
}

impl Cli {
    /// The command that asks `req`.
    #[must_use]
    pub fn command(&self, req: &Request) -> Command {
        let prompt: String =
            req.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n\n");
        let mut cmd = Command::new(&self.exe);
        cmd.args(["-p", &prompt, "--output-format", "json", "--model", &req.model, "--tools", ""]);
        if let Some(s) = &req.system {
            cmd.args(["--system-prompt", s]);
        }
        if let Some(e) = &req.effort {
            cmd.args(["--effort", e]);
        }
        // A schema goes to the CLI, which answers in `structured_output` (without it the
        // text is free prose and every structured caller gets an empty object).
        if let Some(schema) = &req.schema {
            cmd.args(["--json-schema", &schema.to_string()]);
        }
        cmd
    }

    /// The reply in the CLI's output to `req`, asked at `t0`.
    pub fn reply(req: &Request, out: &Output, t0: Instant) -> Result<Reply, LlmError> {
        let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| {
            let said = String::from_utf8_lossy(&out.stderr);
            LlmError::Network(format!("claude CLI: {e}: {}", said.trim()))
        })?;
        if v["is_error"] == true {
            return Err(LlmError::Http {
                status: 500,
                message: v["result"].as_str().unwrap_or("").into(),
            });
        }
        let usage: Usage = serde_json::from_value(v["usage"].clone()).unwrap_or_default();
        let usd =
            v["total_cost_usd"].as_f64().unwrap_or_else(|| super::cost::usd(&req.model, &usage));
        let text = if req.schema.is_some() {
            match &v["structured_output"] {
                Value::Object(_) => v["structured_output"].to_string(),
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_) => {
                    return Err(LlmError::Http {
                        status: 500,
                        message: "the answer does not follow the schema".into(),
                    });
                }
            }
        } else {
            v["result"].as_str().unwrap_or("").into()
        };
        Ok(Reply {
            text,
            model: req.model.clone(),
            stop_reason: "end_turn".into(),
            usage,
            usd,
            backend: "cli".into(),
            ms: t0.elapsed().as_millis() as u64,
        })
    }
}

impl Backend for Cli {
    fn name(&self) -> &'static str {
        "cli"
    }

    fn call(&self, req: &Request) -> Result<Reply, LlmError> {
        let t0 = Instant::now();
        let out = self
            .command(req)
            .output()
            .map_err(|_| LlmError::NotConfigured("claude CLI not found".into()))?;
        Self::reply(req, &out, t0)
    }
}
