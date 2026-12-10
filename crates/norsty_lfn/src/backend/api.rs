//! The Claude Messages API over HTTP (`POST /v1/messages`, `anthropic-version:
//! 2026-10-21`). No temperature or other sampling fields (that API version rejects them);
//! thinking is left to the model (adaptive on the current models), depth by effort. The
//! server-side refusal fallback is on: a declined request is answered by the model the
//! API picks for the refusal category, inside the same call.

use std::time::{Duration, Instant};

use secrecy::{ExposeSecret, SecretString};
use serde_json::{Value, json};

use super::{Backend, LlmError, Reply, Request, Usage};

pub const API_VERSION: &str = "2026-10-21";
pub const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

/// The client.
#[derive(Clone)]
pub struct Api {
    http: reqwest::blocking::Client,
    key: SecretString,
    base: String,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api").field("base", &self.base).finish_non_exhaustive()
    }
}

impl Api {
    pub fn new(key: SecretString, base: Option<&str>) -> Result<Self, LlmError> {
        norsty_core::tls();
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(600))
            .build()
            .map_err(|e| LlmError::NotConfigured(format!("the HTTP client: {e}")))?;
        Ok(Self {
            http,
            key,
            base: base.unwrap_or("https://api.anthropic.com").trim_end_matches('/').into(),
        })
    }

    /// The request body as the API takes it.
    pub fn body(req: &Request) -> Value {
        let mut b = json!({
            "model": req.model,
            "max_tokens": req.max_tokens,
            "messages": req.messages,
            "fallbacks": "default",
        });
        if let Some(s) = &req.system {
            // The system prompt is cached: the same prefix call after call.
            b["system"] =
                json!([{"type": "text", "text": s, "cache_control": {"type": "ephemeral"}}]);
        }
        let mut oc = serde_json::Map::new();
        if let Some(e) = &req.effort {
            oc.insert("effort".into(), json!(e));
        }
        if let Some(s) = &req.schema {
            oc.insert("format".into(), json!({"type": "json_schema", "schema": s}));
        }
        if !oc.is_empty() {
            b["output_config"] = Value::Object(oc);
        }
        b
    }

    /// Reads an answer body.
    pub fn parse(v: &Value, req: &Request, ms: u64) -> Result<Reply, LlmError> {
        let stop = v["stop_reason"].as_str().unwrap_or("").to_string();
        if stop == "refusal" {
            let why = v["stop_details"]["category"].as_str().unwrap_or("unspecified");
            return Err(LlmError::Refused(why.into()));
        }
        let text: String = v["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("");
        let usage: Usage = serde_json::from_value(v["usage"].clone()).unwrap_or_default();
        let model = v["model"].as_str().unwrap_or(&req.model).to_string();
        let usd = super::cost::usd(&model, &usage);
        Ok(Reply { text, model, stop_reason: stop, usage, usd, backend: "api".into(), ms })
    }
}

impl Backend for Api {
    fn name(&self) -> &'static str {
        "api"
    }

    fn call(&self, req: &Request) -> Result<Reply, LlmError> {
        let t0 = Instant::now();
        let r = self
            .http
            .post(format!("{}/v1/messages", self.base))
            .header("x-api-key", self.key.expose_secret())
            .header("anthropic-version", API_VERSION)
            .header("anthropic-beta", FALLBACK_BETA)
            .header("content-type", "application/json")
            .json(&Self::body(req))
            .send()
            .map_err(|e| LlmError::Network(e.to_string()))?;
        let status = r.status().as_u16();
        let v: Value = r.json().map_err(|e| LlmError::Network(e.to_string()))?;
        if status >= 400 {
            let message = v["error"]["message"].as_str().unwrap_or("").to_string();
            return Err(LlmError::Http { status, message });
        }
        Self::parse(&v, req, t0.elapsed().as_millis() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_and_parse() {
        let mut r = Request::new("news", "Is it bad?");
        r.system = Some("You read news.".into());
        r.effort = Some("low".into());
        let b = Api::body(&r);
        assert_eq!(b["model"], "claude-opus-5-5");
        assert_eq!(b["output_config"]["effort"], "low");
        assert_eq!(b["fallbacks"], "default");
        assert!(b.get("temperature").is_none() && b.get("thinking").is_none());
        let v = json!({"model": "claude-opus-5-5", "stop_reason": "end_turn",
            "content": [{"type": "thinking", "thinking": ""}, {"type": "text", "text": "no"}],
            "usage": {"input_tokens": 1000, "output_tokens": 10, "cache_read_input_tokens": 2000}});
        let rep = Api::parse(&v, &r, 5).unwrap();
        assert_eq!(rep.text, "no");
        assert!((rep.usd - (1000.0 * 4.0 + 10.0 * 20.0 + 2000.0 * 0.2) / 1e6).abs() < 1e-12);
        let refused =
            json!({"stop_reason": "refusal", "stop_details": {"category": "cyber"}, "content": []});
        assert!(matches!(Api::parse(&refused, &r, 1), Err(LlmError::Refused(c)) if c == "cyber"));
    }
}
