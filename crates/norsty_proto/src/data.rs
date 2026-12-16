//! The data store and the account's status: `norsty data status | assets | news | bars |
//! company | list | get | rm | ladder | demo-ensure`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where each Alpaca key was found (`.env`, the Keychain, the environment).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KeySource {
    pub name: String,
    pub from: String,
}

/// `data.status`: whether keys are there and the paper account answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Status {
    pub keys: bool,
    pub ok: bool,
    pub sources: Vec<KeySource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Present when the paper account answered.
    #[serde(flatten)]
    pub account: Option<AccountStatus>,
}

/// The paper account as `data.status` shows it (Alpaca's own strings).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AccountStatus {
    pub account: Option<String>,
    pub status: Option<String>,
    pub equity: Option<String>,
    pub currency: Option<String>,
    pub paper: bool,
    pub feed: String,
    pub data: String,
}

/// `data.assets`: symbols and names matching a query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Assets {
    #[serde(rename = "q")]
    pub query: String,
    pub items: Vec<Asset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Asset {
    #[serde(rename = "s")]
    pub symbol: String,
    pub name: Option<String>,
    #[serde(rename = "ex")]
    pub exchange: Option<String>,
}

/// `data.news`: a symbol's stored news, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct News {
    pub symbol: String,
    pub items: Vec<NewsItem>,
    /// Why the fresh fetch failed; the stored items still come.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NewsItem {
    pub id: Option<i64>,
    /// When it became available, epoch seconds.
    #[serde(rename = "t")]
    pub time: i64,
    pub headline: Option<String>,
    pub summary: Option<String>,
    pub source: Option<String>,
    pub url: Option<String>,
    pub symbols: Option<Vec<String>>,
    pub author: Option<String>,
}

/// Bars as columns, times in epoch seconds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BarColumns {
    #[serde(rename = "t")]
    pub time: Vec<i64>,
    #[serde(rename = "o")]
    pub open: Vec<f64>,
    #[serde(rename = "h")]
    pub high: Vec<f64>,
    #[serde(rename = "l")]
    pub low: Vec<f64>,
    #[serde(rename = "c")]
    pub close: Vec<f64>,
    #[serde(rename = "v")]
    pub volume: Vec<f64>,
}

/// `data.bars`: the stored daily bars (split-adjusted, regular session) and minute bars
/// (extended sessions).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Bars {
    pub symbol: String,
    #[serde(rename = "d")]
    pub daily: BarColumns,
    #[serde(rename = "m")]
    pub minutes: BarColumns,
    /// Present when the call asked for a refresh first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<Refresh>,
}

/// What a refresh before `data.bars` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Refresh {
    Done {
        /// Minute bars and closed daily bars written.
        minutes: u64,
        daily: u64,
        /// The first minute asked for (a date).
        from: String,
        /// When, epoch seconds.
        at: i64,
    },
    Failed {
        error: String,
    },
}

/// `data.company`: the SEC profile and the recent filings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Company {
    pub symbol: String,
    pub name: Option<String>,
    pub cik: i64,
    pub sic: Option<String>,
    pub industry: Option<String>,
    pub exchanges: Option<Vec<String>>,
    pub tickers: Option<Vec<String>>,
    pub state: Option<String>,
    pub fiscal_year_end: Option<String>,
    pub website: Option<String>,
    pub phone: Option<String>,
    pub category: Option<String>,
    pub address: String,
    pub last_report: Option<String>,
    pub filings: Vec<Filing>,
    /// Seconds since the profile was fetched.
    pub fetched: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Filing {
    pub form: String,
    pub filed: String,
    pub description: Option<String>,
    pub url: String,
}

/// `data.list`: what the store holds, by kind, symbol and timeframe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Listing {
    pub sets: Vec<DataSet>,
    pub bytes: u64,
    pub root: String,
    /// The symbol asked for, if one was.
    pub symbol: Option<String>,
}

/// One stored set: years when the whole store is listed, months for one symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DataSet {
    pub kind: String,
    pub symbol: String,
    #[serde(rename = "tf")]
    pub timeframe: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub years: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub months: Option<Vec<String>>,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u64>,
    /// The symbol's rows live in a file shared with other symbols (the daily file).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_file: Option<bool>,
}

/// `data.get`: one download done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Downloaded {
    pub ok: bool,
    pub kind: String,
    pub symbol: String,
    #[serde(rename = "tf", default, skip_serializing_if = "Option::is_none")]
    pub timeframe: Option<String>,
    pub from: String,
    pub to: String,
    pub rows: u64,
}

/// `data.remove`: files or rows removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Removed {
    pub ok: bool,
    pub kind: String,
    pub symbol: String,
    #[serde(rename = "tf")]
    pub timeframe: String,
    pub removed: u64,
}

/// `data.demo_ensure`: the demo store is there, built now or before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DemoEnsured {
    pub dir: String,
    pub built: bool,
}

/// `pnf.ladder`: the token sequence of one symbol's daily closes at several box sizes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Ladder {
    pub symbol: String,
    #[serde(rename = "t")]
    pub time: Vec<i64>,
    #[serde(rename = "c")]
    pub close: Vec<f64>,
    pub rows: Vec<LadderRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LadderRow {
    /// The box size in percent.
    #[serde(rename = "box")]
    pub box_size: f64,
    pub text: String,
    pub columns: Vec<LadderColumn>,
}

/// One column: `X` or `O`, its first and last bar, its length in boxes, its token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LadderColumn(pub String, pub u64, pub u64, pub u64, pub String);
