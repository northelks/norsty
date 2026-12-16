//! The Alpaca paper account, read only: a blocking GET with the user's keys.

use anyhow::{anyhow, bail};
use serde_json::Value;

use norsty_core::config::Settings;

use crate::Api;

impl Api {
    /// A GET on the paper trading host (`/v2/...`); an answer of 400 or more is an error with
    /// Alpaca's message.
    pub fn paper_get(&self, path: &str) -> anyhow::Result<Value> {
        paper_get(self.settings(), path)
    }
}

/// [`Api::paper_get`] with the settings alone.
pub(crate) fn paper_get(settings: &Settings, path: &str) -> anyhow::Result<Value> {
    {
        let (key, secret) = settings.alpaca_keys().ok_or_else(|| anyhow!("no Alpaca keys"))?;
        norsty_core::tls();
        let http = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()?;
        let response = http
            .get(format!("{}{path}", settings.alpaca_paper_url.trim_end_matches('/')))
            .header("APCA-API-KEY-ID", key)
            .header("APCA-API-SECRET-KEY", secret)
            .send()?;
        let code = response.status().as_u16();
        let body: Value = response.json().unwrap_or(Value::Null);
        if code >= 400 {
            bail!("{code}: {}", body["message"].as_str().unwrap_or("refused"));
        }
        Ok(body)
    }
}
