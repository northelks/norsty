//! Alpaca over HTTP: the one place that signs a request, sends it and reads the answer.
//! The keys are never logged.

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue};
use reqwest::{Method, RequestBuilder};
use serde_json::Value;

use crate::BrokerError;

/// TLS on `ring` only: installs ring as the process's rustls provider, once. Every HTTP
/// client is built after this (reqwest has no provider of its own here, so there is no
/// aws-lc and no cmake in the build).
pub fn tls() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // An error only says a provider was installed already, which is all this wants.
        if rustls::crypto::ring::default_provider().install_default().is_err() {
            tracing::debug!("tls: a rustls provider was installed already");
        }
    });
}

fn network(error: impl std::fmt::Display) -> BrokerError {
    BrokerError::Network(error.to_string())
}

/// Signed requests with one key pair; the keys go in every request's headers.
#[derive(Debug, Clone)]
pub struct Http(reqwest::Client);

/// An answer that arrived, whatever its status.
pub(crate) struct Answer {
    pub(crate) status: u16,
    /// When the minute's limit starts anew, epoch seconds.
    pub(crate) reset: Option<i64>,
    body: String,
}

impl Answer {
    /// The JSON of a good answer, Alpaca's message of a bad one.
    pub(crate) fn json(self) -> Result<Value, BrokerError> {
        let parsed = serde_json::from_str::<Value>(&self.body);
        if self.status >= 400 {
            let said = parsed.ok().and_then(|v| Some(v["message"].as_str()?.to_owned()));
            let message = said.unwrap_or_else(|| self.body.chars().take(200).collect());
            return Err(BrokerError::Http { status: self.status, message });
        }
        if self.body.trim().is_empty() {
            return Ok(Value::Null);
        }
        parsed.map_err(|e| BrokerError::Shape(format!("not JSON: {e}")))
    }
}

impl Http {
    pub fn new(key: &str, secret: &str, timeout: Duration) -> Result<Self, BrokerError> {
        tls();
        let hidden = |text: &str| {
            let mut value = HeaderValue::from_str(text).map_err(network)?;
            value.set_sensitive(true);
            Ok::<_, BrokerError>(value)
        };
        let mut headers = HeaderMap::new();
        headers.insert("APCA-API-KEY-ID", hidden(key)?);
        headers.insert("APCA-API-SECRET-KEY", hidden(secret)?);
        let client = reqwest::Client::builder()
            .default_headers(headers)
            .timeout(timeout)
            .connect_timeout(timeout.min(Duration::from_secs(15)))
            .build()
            .map_err(network)?;
        Ok(Self(client))
    }

    pub(crate) fn request(&self, method: Method, url: &str) -> RequestBuilder {
        self.0.request(method, url)
    }

    pub(crate) async fn send(&self, request: RequestBuilder) -> Result<Answer, BrokerError> {
        // Without the URL: it holds the symbols asked for, and the message is shown.
        let lost = |e: reqwest::Error| network(e.without_url());
        let response = request.send().await.map_err(lost)?;
        let reset = response.headers().get("x-ratelimit-reset");
        Ok(Answer {
            status: response.status().as_u16(),
            reset: reset.and_then(|v| v.to_str().ok()?.parse().ok()),
            body: response.text().await.map_err(lost)?,
        })
    }

    pub(crate) async fn json(&self, request: RequestBuilder) -> Result<Value, BrokerError> {
        self.send(request).await?.json()
    }

    pub(crate) async fn get(
        &self,
        url: &str,
        query: &[(&str, &str)],
    ) -> Result<Value, BrokerError> {
        self.json(self.request(Method::GET, url).query(query)).await
    }
}
