//! The client of the downloads: GET requests only, paced to the plan's limit and retried.

use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use serde_json::Value;

use crate::{BrokerError, Http};

/// Requests in flight; the pace per minute stays the same.
const WORKERS: usize = 4;
const RETRIES: usize = 8;

/// Where the client goes and how it signs in.
#[derive(Debug, Clone, Copy)]
pub struct Access<'a> {
    pub key: &'a str,
    pub secret: &'a str,
    pub data_url: &'a str,
    pub trading_url: &'a str,
    /// Requests a minute the plan allows.
    pub per_minute: u32,
}

/// A blocking client: call it off the async runtime's threads.
#[derive(Debug)]
pub struct Client {
    http: Http,
    runtime: tokio::runtime::Runtime,
    interval: Duration,
    next: Mutex<Instant>,
    pub(crate) data_url: String,
    pub(crate) trading_url: String,
}

impl Client {
    pub fn new(access: &Access<'_>) -> Result<Self, BrokerError> {
        let http = Http::new(access.key, access.secret, Duration::from_secs(60))?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| BrokerError::Network(e.to_string()))?;
        Ok(Self {
            http,
            runtime,
            interval: Duration::from_secs(60) / access.per_minute.max(1),
            next: Mutex::new(Instant::now()),
            data_url: access.data_url.trim_end_matches('/').to_owned(),
            trading_url: access.trading_url.trim_end_matches('/').to_owned(),
        })
    }

    /// Hands out request slots `interval` apart, across threads.
    fn pace(&self) {
        let wait = {
            let mut next = self.next.lock();
            let slot = (*next).max(Instant::now());
            *next = slot + self.interval;
            slot.saturating_duration_since(Instant::now())
        };
        std::thread::sleep(wait);
    }

    /// The JSON answer of a GET. A full minute (429), a busy server and a broken connection
    /// are waited out; any other refusal is an error at once.
    pub(crate) fn get(&self, url: &str, params: &[(&str, String)]) -> Result<Value, BrokerError> {
        let mut delay = 2;
        let mut attempt = 0;
        loop {
            self.pace();
            let request = self.http.request(reqwest::Method::GET, url).query(params);
            let (error, wait) = match self.runtime.block_on(self.http.send(request)) {
                Ok(answer) => {
                    let (status, reset) = (answer.status, answer.reset);
                    let error = match answer.json() {
                        Ok(body) => return Ok(body),
                        Err(error) => error,
                    };
                    if status == 429 {
                        let left = reset.map_or(60, |r| r - norsty_market::clock::wall());
                        (error, left.clamp(1, 60).unsigned_abs())
                    } else if status >= 500 || status == 408 {
                        (error, delay)
                    } else {
                        return Err(error);
                    }
                }
                Err(error) => (error, delay),
            };
            if attempt == RETRIES {
                return Err(error);
            }
            tracing::warn!("{error} from {url}, again in {wait} s");
            std::thread::sleep(Duration::from_secs(wait));
            attempt += 1;
            delay = (delay * 2).min(120);
        }
    }

    /// Every page of `url` (`next_page_token`), handed to `each`.
    pub(crate) fn pages(
        &self,
        url: &str,
        params: &[(&str, String)],
        mut each: impl FnMut(&Value),
    ) -> Result<(), BrokerError> {
        let mut params = params.to_vec();
        loop {
            let page = self.get(url, &params)?;
            if !page.is_object() {
                return Err(BrokerError::Network(format!("{url}: unexpected answer")));
            }
            each(&page);
            let Some(token) = page["next_page_token"].as_str().filter(|t| !t.is_empty()) else {
                return Ok(());
            };
            params.retain(|(name, _)| *name != "page_token");
            params.push(("page_token", token.to_owned()));
        }
    }

    /// `work` over `items` with a few requests in flight; the results in order.
    pub fn parallel<T: Sync, R: Send>(&self, items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
        let next = AtomicUsize::new(0);
        let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..WORKERS.min(items.len()))
                .map(|_| {
                    scope.spawn(|| {
                        let mut mine = Vec::new();
                        while let Some((i, item)) = {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            items.get(i).map(|item| (i, item))
                        } {
                            mine.push((i, work(item)));
                        }
                        mine
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|w| w.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
                .collect()
        });
        done.sort_by_key(|(i, _)| *i);
        done.into_iter().map(|(_, result)| result).collect()
    }
}
