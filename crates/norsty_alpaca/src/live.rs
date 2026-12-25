//! What the screens show now: snapshots, the day's movers, the paper account. The answers are
//! Alpaca's JSON as it came; the feed picks what it sends on.

use std::time::Duration;

use serde_json::Value;

use crate::{Access, BrokerError, Http};

#[derive(Debug, Clone)]
pub struct Live {
    http: Http,
    data: String,
    trading: String,
    feed: String,
}

impl Live {
    /// `feed` is `iex` on the free plan, `sip` on the paid one.
    pub fn new(access: &Access<'_>, feed: &str) -> Result<Self, BrokerError> {
        Ok(Self {
            http: Http::new(access.key, access.secret, Duration::from_secs(15))?,
            data: access.data_url.trim_end_matches('/').to_owned(),
            trading: access.trading_url.trim_end_matches('/').to_owned(),
            feed: feed.to_owned(),
        })
    }

    async fn data(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, BrokerError> {
        self.http.get(&format!("{}{path}", self.data), query).await
    }

    async fn trading(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, BrokerError> {
        self.http.get(&format!("{}{path}", self.trading), query).await
    }

    /// The last trade, the day's bar and the day before's by symbol, at most 100 of them.
    pub async fn snapshots(&self, symbols: &[String]) -> Result<Value, BrokerError> {
        let query = [("symbols", &*symbols.join(",")), ("feed", &*self.feed)];
        self.data("/v2/stocks/snapshots", &query).await
    }

    /// The day's gainers and losers.
    pub async fn movers(&self) -> Result<Value, BrokerError> {
        self.data("/v1beta1/screener/stocks/movers", &[("top", "30")]).await
    }

    /// The most traded of the day by volume.
    pub async fn most_traded(&self) -> Result<Value, BrokerError> {
        let query = [("by", "volume"), ("top", "40")];
        self.data("/v1beta1/screener/stocks/most-actives", &query).await
    }

    /// The minute bars of `symbols` since `start` (RFC 3339).
    pub async fn minutes(&self, symbols: &[String], start: &str) -> Result<Value, BrokerError> {
        let query = [
            ("symbols", &*symbols.join(",")),
            ("timeframe", "1Min"),
            ("start", start),
            ("feed", &*self.feed),
            ("limit", "10000"),
        ];
        self.data("/v2/stocks/bars", &query).await
    }

    pub async fn account(&self) -> Result<Value, BrokerError> {
        self.trading("/v2/account", &[]).await
    }

    pub async fn positions(&self) -> Result<Value, BrokerError> {
        self.trading("/v2/positions", &[]).await
    }

    /// The newest orders, whatever became of them.
    pub async fn orders(&self) -> Result<Value, BrokerError> {
        let query = [("status", "all"), ("limit", "80"), ("direction", "desc")];
        self.trading("/v2/orders", &query).await
    }
}
