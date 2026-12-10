//! The REST client for bulk downloads: pacing, retries, pagination, pause and stop.
//!
//! It names no broker (plan 6.11): the broker crate builds its [`Endpoint`] (the hosts, the
//! signed headers, the pace) from the user's login, and the client only sends GET requests
//! with it. The headers are never logged. Every request passes the control checkpoint
//! first, so a pause or a stop from the tray takes effect within one request.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::Value;

use crate::IngestError;
use crate::control::Control;

/// Requests in flight; the pace per minute stays the same.
pub const WORKERS: usize = 4;

/// Where the download goes and how it signs in, built by the broker crate.
pub struct Endpoint {
    /// Plan 6.11: the source that knows its paths, paging and answers.
    pub bars: std::sync::Arc<dyn crate::source::MarketDownload>,
    /// The market data host.
    pub data_url: String,
    /// Sent with every request (the sign-in, marked sensitive).
    pub headers: reqwest::header::HeaderMap,
    /// Requests per minute the source allows.
    pub rpm: u32,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("data_url", &self.data_url)
            .field("rpm", &self.rpm)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub struct DataClient {
    http: reqwest::Client,
    rt: tokio::runtime::Runtime,
    control: Option<Arc<Control>>,
    interval: Duration,
    next: Mutex<Instant>,
    retries: usize,
    requests: AtomicU64,
    data_url: String,
    bars: std::sync::Arc<dyn crate::source::MarketDownload>,
}

/// A source's error as the download's.
pub fn from_fetch(e: crate::source::FetchError) -> IngestError {
    match e {
        crate::source::FetchError::Stopped => IngestError::Stopped,
        crate::source::FetchError::Failed(m) => IngestError::Other(m),
    }
}

impl crate::source::Fetch for DataClient {
    fn get(
        &self,
        url: &str,
        params: &[(&str, String)],
    ) -> Result<Value, crate::source::FetchError> {
        DataClient::get(self, url, params).map_err(|e| match e {
            IngestError::Stopped => crate::source::FetchError::Stopped,
            e @ (IngestError::Store(_) | IngestError::Jobs(_) | IngestError::Other(_)) => {
                crate::source::FetchError::Failed(e.to_string())
            }
        })
    }
}

impl DataClient {
    /// The source of bars the download asks (plan 6.11).
    pub fn bars_source(&self) -> &dyn crate::source::MarketDownload {
        self.bars.as_ref()
    }

    pub fn new(endpoint: Endpoint, control: Option<Arc<Control>>) -> Result<Self, IngestError> {
        let http = {
            norsty_core::tls();
            reqwest::Client::builder()
        }
        .default_headers(endpoint.headers)
        .timeout(Duration::from_secs(60))
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| IngestError::Other(e.to_string()))?;
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| IngestError::Other(e.to_string()))?;
        Ok(Self {
            http,
            rt,
            control,
            interval: Duration::from_secs_f64(60.0 / f64::from(endpoint.rpm.max(1))),
            next: Mutex::new(Instant::now()),
            retries: 8,
            requests: AtomicU64::new(0),
            data_url: endpoint.data_url.trim_end_matches('/').to_string(),
            bars: endpoint.bars,
        })
    }

    pub fn data(&self, path: &str) -> String {
        format!("{}{path}", self.data_url)
    }

    pub fn requests(&self) -> u64 {
        self.requests.load(Ordering::Relaxed)
    }

    pub fn checkpoint(&self) -> Result<(), IngestError> {
        match &self.control {
            Some(c) => c.checkpoint().map_err(|_| IngestError::Stopped),
            None => Ok(()),
        }
    }

    /// Hands out request slots `interval` apart, across threads.
    fn pace(&self) {
        let wait = {
            let mut next = self.next.lock();
            let now = Instant::now();
            let slot = (*next).max(now);
            *next = slot + self.interval;
            slot.saturating_duration_since(now)
        };
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
    }

    pub fn get(&self, url: &str, params: &[(&str, String)]) -> Result<Value, IngestError> {
        let mut delay = 2.0f64;
        for attempt in 0..=self.retries {
            self.checkpoint()?;
            self.pace();
            self.requests.fetch_add(1, Ordering::Relaxed);
            let res = self.rt.block_on(async {
                let r = self.http.get(url).query(params).send().await?;
                let status = r.status();
                let reset = r
                    .headers()
                    .get("x-ratelimit-reset")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<i64>().ok());
                let body = r.text().await?;
                Ok::<_, reqwest::Error>((status, reset, body))
            });
            let err = match res {
                Err(e) => (if e.is_timeout() {
                    "ReadTimeout"
                } else if e.is_connect() {
                    "ConnectError"
                } else {
                    "TransportError"
                })
                .to_string(),
                Ok((s, _, body)) if s.as_u16() == 200 => {
                    return serde_json::from_str(&body)
                        .map_err(|e| IngestError::Other(format!("{url}: not JSON: {e}")));
                }
                Ok((s, reset, _)) if s.as_u16() == 429 => {
                    // Rate limited: wait for the window to reset, then go on.
                    let wait = reset.map_or(60.0, |r| {
                        ((r - jiff::Timestamp::now().as_second()) as f64).clamp(1.0, 60.0)
                    });
                    tracing::warn!("429 from {url}, waiting {wait:.0}s");
                    std::thread::sleep(Duration::from_secs_f64(wait));
                    continue;
                }
                Ok((s, _, body)) if s.as_u16() < 500 && s.as_u16() != 408 => {
                    return Err(IngestError::Other(format!(
                        "{} from {url}: {}",
                        s.as_u16(),
                        body.chars().take(200).collect::<String>()
                    )));
                }
                Ok((s, _, _)) => format!("HTTP {}", s.as_u16()),
            };
            if attempt == self.retries {
                return Err(IngestError::Other(format!(
                    "{url}: {err} after {} retries",
                    self.retries
                )));
            }
            tracing::warn!("{err} from {url}, retry in {delay:.0}s");
            std::thread::sleep(Duration::from_secs_f64(delay));
            delay = (delay * 2.0).min(120.0);
        }
        Err(IngestError::Other(url.to_string()))
    }

    /// Follows `next_page_token` until the end, handing each page to `f`.
    pub fn pages(
        &self,
        url: &str,
        params: &[(&str, String)],
        mut f: impl FnMut(&Value),
    ) -> Result<(), IngestError> {
        let mut p: Vec<(&str, String)> = params.to_vec();
        loop {
            let page = self.get(url, &p)?;
            if !page.is_object() {
                return Err(IngestError::Other(format!("{url}: unexpected answer")));
            }
            f(&page);
            let Some(tok) = page["next_page_token"].as_str().filter(|t| !t.is_empty()) else {
                return Ok(());
            };
            p.retain(|(k, _)| *k != "page_token");
            p.push(("page_token", tok.to_string()));
        }
    }

    /// `f` over `items` with a few requests in flight; results in order.
    pub fn parallel<T: Sync, R: Send>(&self, items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
        if items.len() <= 1 {
            return items.iter().map(&f).collect();
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let out: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
        std::thread::scope(|s| {
            for _ in 0..WORKERS.min(items.len()) {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= items.len() {
                            break;
                        }
                        let r = f(&items[i]);
                        out.lock()[i] = Some(r);
                    }
                });
            }
        });
        out.into_inner().into_iter().map(|r| r.expect("every item ran")).collect()
    }
}
