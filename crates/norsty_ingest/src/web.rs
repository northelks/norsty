//! A small blocking HTTP client for the public sources (Treasury, the Fed, FINRA,
//! Wikimedia, FRED, SEC): a named user agent, a gap between requests, retries on 429 and
//! 5xx. Answers are data; nothing in them is executed.

use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::IngestError;

#[derive(Debug)]
pub struct Web {
    http: reqwest::Client,
    rt: tokio::runtime::Runtime,
    gap: Duration,
    last: Mutex<Option<Instant>>,
}

impl Web {
    pub fn new(user_agent: &str, gap: Duration) -> Result<Self, IngestError> {
        let http = {
            norsty_core::tls();
            reqwest::Client::builder()
        }
        .user_agent(user_agent)
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| IngestError::Other(e.to_string()))?;
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| IngestError::Other(e.to_string()))?;
        Ok(Self { http, rt, gap, last: Mutex::new(None) })
    }

    fn wait(&self) {
        let mut last = self.last.lock();
        if let Some(t) = *last {
            std::thread::sleep(self.gap.saturating_sub(t.elapsed()));
        }
        *last = Some(Instant::now());
    }

    /// (status, body) of a GET; retried on 429 and 5xx.
    pub fn get(
        &self,
        url: &str,
        query: &[(&str, String)],
        headers: &[(&str, &str)],
    ) -> Result<(u16, String), IngestError> {
        for attempt in 0..4u32 {
            self.wait();
            let r = self.rt.block_on(async {
                let mut req = self.http.get(url).query(query);
                for (k, v) in headers {
                    req = req.header(*k, *v);
                }
                let resp = req.send().await?;
                let s = resp.status().as_u16();
                Ok::<_, reqwest::Error>((s, resp.text().await?))
            });
            match r {
                Ok((s, _)) if (s == 429 || s >= 500) && attempt < 3 => {
                    std::thread::sleep(Duration::from_secs(1 << attempt))
                }
                Ok(x) => return Ok(x),
                Err(_) if attempt < 3 => std::thread::sleep(Duration::from_secs(1 << attempt)),
                Err(e) => return Err(IngestError::Other(e.to_string())),
            }
        }
        Err(IngestError::Other(format!("{url}: no answer")))
    }

    /// The body of a GET that must succeed.
    pub fn text(
        &self,
        url: &str,
        query: &[(&str, String)],
        headers: &[(&str, &str)],
    ) -> Result<String, IngestError> {
        let (s, body) = self.get(url, query, headers)?;
        if s != 200 {
            return Err(IngestError::Other(format!("HTTP {s} from {url}")));
        }
        Ok(body)
    }
}
