//! Alpaca, read only: data (bars, latest quotes, news) and the accounts. It signs in with
//! the OAuth token of the user's login (one token for the live and the paper account) or,
//! without one, with the live keys. Every request goes through one rate limiter (the plan's limit less room for
//! the app: `NORSTY_DATA_RPM`), a timeout, and retries with backoff on 429 and 5xx. The
//! client has no method that sends, changes or cancels an order, and refuses every HTTP
//! method but GET.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use secrecy::ExposeSecret;
use serde_json::Value;

use crate::BrokerError;

/// How the client signs its requests (secrets print as `[REDACTED]`).
#[derive(Clone, Debug)]
pub enum Auth {
    /// The live account's key pair (`APCA-API-KEY-ID`, `APCA-API-SECRET-KEY`).
    Keys { key: secrecy::SecretString, secret: secrecy::SecretString },
    /// The OAuth token of the user's login (`Authorization: Bearer`).
    Bearer(secrecy::SecretString),
}

/// Which of the user's accounts a trading request reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Account {
    Live,
    Paper,
}

/// The client.
#[derive(Clone)]
pub struct Alpaca {
    http: reqwest::Client,
    auth: Auth,
    trading: String,
    paper: String,
    data: String,
    feed: String,
    limiter: Arc<DefaultDirectRateLimiter>,
    retries: u32,
}

impl std::fmt::Debug for Alpaca {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Alpaca")
            .field("auth", &if self.oauth() { "oauth" } else { "keys" })
            .field("data", &self.data)
            .field("feed", &self.feed)
            .finish_non_exhaustive()
    }
}

impl Alpaca {
    /// Whether the client signs in with the OAuth token.
    pub fn oauth(&self) -> bool {
        matches!(self.auth, Auth::Bearer(_))
    }

    /// With the live keys.
    pub fn new(
        key: secrecy::SecretString,
        secret: secrecy::SecretString,
        trading: &str,
        data: &str,
        feed: &str,
        rpm: u32,
    ) -> Self {
        Self::with_auth(Auth::Keys { key, secret }, trading, data, feed, rpm)
    }

    pub fn with_auth(auth: Auth, trading: &str, data: &str, feed: &str, rpm: u32) -> Self {
        let per_min = NonZeroU32::new(rpm.max(1)).unwrap_or(NonZeroU32::MIN);
        Self {
            http: {
                norsty_core::tls();
                reqwest::Client::builder()
            }
            .timeout(Duration::from_secs(20))
            .build()
            .expect("http client"),
            auth,
            trading: trading.trim_end_matches('/').into(),
            paper: "https://paper-api.alpaca.markets".into(),
            data: data.trim_end_matches('/').into(),
            feed: feed.into(),
            limiter: Arc::new(RateLimiter::direct(Quota::per_minute(per_min))),
            retries: 3,
        }
    }

    /// A GET with the limiter, the timeout and retries (429 and 5xx, 0.5 s doubling).
    async fn get(&self, url: &str, query: &[(&str, String)]) -> Result<Value, BrokerError> {
        let mut wait = Duration::from_millis(500);
        for attempt in 0..=self.retries {
            self.limiter.until_ready().await;
            let req = self.http.get(url).query(query);
            let req = match &self.auth {
                Auth::Keys { key, secret } => req
                    .header("APCA-API-KEY-ID", key.expose_secret())
                    .header("APCA-API-SECRET-KEY", secret.expose_secret()),
                Auth::Bearer(t) => req.bearer_auth(t.expose_secret()),
            };
            let res = req.send().await;
            match res {
                Ok(r) if r.status().is_success() => {
                    return r.json().await.map_err(|e| BrokerError::Network(e.to_string()));
                }
                Ok(r)
                    if (r.status().as_u16() == 429 || r.status().is_server_error())
                        && attempt < self.retries =>
                {
                    tracing::warn!(status = r.status().as_u16(), attempt, "alpaca: retrying");
                }
                Ok(r) => {
                    let status = r.status().as_u16();
                    let message = r.text().await.unwrap_or_default().chars().take(300).collect();
                    return Err(BrokerError::Http { status, message });
                }
                Err(e) if attempt < self.retries && (e.is_timeout() || e.is_connect()) => {
                    tracing::warn!(error = %e, attempt, "alpaca: retrying");
                }
                Err(e) => return Err(BrokerError::Network(e.to_string())),
            }
            tokio::time::sleep(wait).await;
            wait *= 2;
        }
        Err(BrokerError::Network("retries exhausted".into()))
    }

    /// The feed the data comes from (`iex`, `sip`).
    pub fn feed(&self) -> &str {
        &self.feed
    }

    /// News of symbols (newest first); the text is untrusted: callers wrap it.
    pub async fn news(&self, symbols: &[String], limit: u32) -> Result<Value, BrokerError> {
        self.get(
            &format!("{}/v1beta1/news", self.data),
            &[("symbols", symbols.join(",")), ("limit", limit.to_string())],
        )
        .await
    }

    /// Corporate actions (`/v1/corporate-actions`: dividends, splits) with the API's query.
    pub async fn corporate_actions(&self, query: &[(&str, String)]) -> Result<Value, BrokerError> {
        self.get(&format!("{}/v1/corporate-actions", self.data), query).await
    }

    /// The asset list.
    pub async fn assets(&self) -> Result<Value, BrokerError> {
        self.get(
            &format!("{}/v2/assets", self.trading),
            &[("status", "active".into()), ("asset_class", "us_equity".into())],
        )
        .await
    }
}

/// The trading paths the client may read (GET only): the account and what hangs off it.
const READABLE: &[&str] = &[
    "/v2/account",
    "/v2/positions",
    "/v2/orders",
    "/v2/clock",
    "/v2/account/portfolio/history",
    "/v2/account/configurations",
    "/v2/account/activities",
];

impl Alpaca {
    /// A read of the live account's trading API: `path` must be one of the readable
    /// paths (or under `/v2/account/activities/`); anything else is refused here.
    pub async fn read(&self, path: &str, query: &[(&str, String)]) -> Result<Value, BrokerError> {
        if !READABLE.contains(&path) && !path.starts_with("/v2/account/activities/") {
            return Err(BrokerError::Http {
                status: 405,
                message: format!("not readable: {path}"),
            });
        }
        self.get(&format!("{}{path}", self.trading), query).await
    }

    /// The live or the paper account, read only; each answers only to its own keys.
    pub async fn account_of(&self, which: Account) -> Result<Value, BrokerError> {
        let base = match which {
            Account::Live => &self.trading,
            Account::Paper => &self.paper,
        };
        self.get(&format!("{base}/v2/account"), &[]).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use axum::{Json, Router, http::StatusCode, routing::get};

    use super::*;

    #[tokio::test]
    async fn retries_on_429_then_answers_and_hides_keys() {
        static CALLS: AtomicU32 = AtomicU32::new(0);
        let app = Router::new().route(
            "/v2/account",
            get(|h: axum::http::HeaderMap| async move {
                assert_eq!(h["APCA-API-KEY-ID"], "kid");
                if CALLS.fetch_add(1, Ordering::SeqCst) < 2 {
                    Err(StatusCode::TOO_MANY_REQUESTS)
                } else {
                    Ok(Json(serde_json::json!({"equity": "1000"})))
                }
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let a = Alpaca::new(
            "kid".to_string().into(),
            "very-secret".to_string().into(),
            &base,
            &base,
            "iex",
            6000,
        );
        let acct = a.account_of(Account::Live).await.unwrap();
        assert_eq!(acct["equity"], "1000");
        assert_eq!(CALLS.load(Ordering::SeqCst), 3);
        assert!(!format!("{a:?}").contains("very-secret"));
    }
}
