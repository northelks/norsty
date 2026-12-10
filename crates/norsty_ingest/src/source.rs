//! The source of the bulk download. The host (this crate) keeps the pace, the retries, the
//! jobs and the store writes and hands its paced GET to the source ([`Fetch`]); the source
//! (`norsty_alpaca::download`) knows its paths, its parameters, its paging and the shape of
//! its answers, and gives rows back. The trait lives here, not in the broker crate, because
//! the broker crate depends on this one.

/// Why a request of the host gave nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// The download was stopped (paused, or its parent exited): stop quietly.
    Stopped,
    Failed(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stopped => f.write_str("stopped"),
            Self::Failed(e) => f.write_str(e),
        }
    }
}

/// The host's paced, retried GET of a JSON answer.
pub trait Fetch {
    fn get(&self, url: &str, params: &[(&str, String)]) -> Result<serde_json::Value, FetchError>;
}

/// One bar as a source gives it, before the store's own layout.
#[derive(Debug, Clone, PartialEq)]
pub struct BarRow {
    pub symbol: String,
    /// The bar's start, RFC 3339.
    pub t: String,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
    /// Trades in the bar, when the source counts them.
    pub n: Option<i64>,
    /// The volume-weighted price, when the source gives it.
    pub vw: Option<f64>,
}

/// One news item as the source gives it: the text raw (the host cleans it and checks its
/// hygiene on the markup), the times RFC 3339.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NewsRow {
    pub id: i64,
    pub created_at: String,
    pub updated_at: Option<String>,
    pub headline: String,
    pub summary: String,
    pub content: String,
    pub author: String,
    pub source: String,
    pub url: String,
    pub symbols: Vec<String>,
}

/// A trading day: its date and its hours (`HH:MM` or `HHMM`, New York; empty when the
/// source does not say).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CalendarDay {
    pub date: String,
    pub open: String,
    pub close: String,
    pub session_open: String,
    pub session_close: String,
}

/// A listed equity and what the broker allows with it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AssetRow {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub tradable: bool,
    pub fractionable: bool,
    pub shortable: bool,
    pub easy_to_borrow: bool,
    pub marginable: bool,
    pub has_options: bool,
}

/// A split: new shares per old share (4.0 for 4:1, 0.125 for 1:8), on its ex-date.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SplitRow {
    pub symbol: String,
    pub ex_date: String,
    pub ratio: f64,
}

/// A cash dividend a share.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DividendRow {
    pub symbol: String,
    pub ex_date: String,
    pub rate: f64,
    pub special: bool,
    pub payable_date: Option<String>,
}

/// A source of market data in bulk: bars (many symbols a request, every page), news, the
/// trading calendar and the asset list.
pub trait MarketDownload: Send + Sync + std::fmt::Debug {
    fn name(&self) -> &str;
    /// How many symbols one request may name.
    fn batch(&self) -> usize {
        100
    }
    /// Raw (unadjusted) bars of `symbols` in `tf` (`1d`, `1m`) from `start` to `end`
    /// (RFC 3339, UTC, `end` excluded) of `feed` (`sip`, `iex`), through `http`.
    fn bar_rows(
        &self,
        http: &dyn Fetch,
        symbols: &[String],
        tf: &str,
        start: &str,
        end: &str,
        feed: &str,
    ) -> Result<Vec<BarRow>, FetchError>;
    /// News published from `start` to `end` (RFC 3339, UTC), oldest first, every page.
    fn news_rows(
        &self,
        http: &dyn Fetch,
        start: &str,
        end: &str,
    ) -> Result<Vec<NewsRow>, FetchError>;
    /// Trading days from `start` to `end` (`YYYY-MM-DD`).
    fn calendar(
        &self,
        http: &dyn Fetch,
        start: &str,
        end: &str,
    ) -> Result<Vec<CalendarDay>, FetchError>;
    /// US equities listed now (`active`) or not any more (`inactive`).
    fn assets(&self, http: &dyn Fetch, active: bool) -> Result<Vec<AssetRow>, FetchError>;
    /// Splits and cash dividends with ex-dates from `start` to `end` (`YYYY-MM-DD`).
    fn corporate_actions(
        &self,
        http: &dyn Fetch,
        start: &str,
        end: &str,
    ) -> Result<(Vec<SplitRow>, Vec<DividendRow>), FetchError>;
}
