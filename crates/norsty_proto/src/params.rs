//! The arguments of `norsty serve`'s methods (plan A3) that `tools` does not hold: the data,
//! agents', programs', gates', search and control calls of the Terminal. A field's doc
//! comment is its description in the method's schema.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A method without arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Nothing {}

/// One symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Symbol {
    pub symbol: String,
}

/// `data.assets`: the assets whose symbol or name matches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Assets {
    /// Part of a symbol or a name; empty for the first assets.
    #[serde(default)]
    pub query: String,
    /// Default 30.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

/// `data.bars` and `data.news`: what is stored for a symbol, brought up to now first when
/// stale or when `refresh` asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Stored {
    pub symbol: String,
    /// The newest this many.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// Fetch before answering even when the stored copy is fresh.
    #[serde(default)]
    pub refresh: bool,
}

/// `data.company`: the profile and the filings of a symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Company {
    pub symbol: String,
    /// Fetch before answering even when the stored copy is fresh.
    #[serde(default)]
    pub refresh: bool,
}

/// `data.list`: every stored set, or the months of one symbol's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Listing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

/// What a download or a removal is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DataKind {
    Bars,
    News,
    Company,
}

impl DataKind {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bars => "bars",
            Self::News => "news",
            Self::Company => "company",
        }
    }
}

/// `data.get` and `data.remove`: one set of a symbol over a span of months.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Span {
    pub kind: DataKind,
    pub symbol: String,
    /// 1m (default), 5m, 15m, 1h or 1d; bars only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeframe: Option<String>,
    /// The first month, YYYY-MM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The last month, YYYY-MM or now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

/// `data.demo_ensure`: the synthetic demo market in a folder, built when missing or old.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Folder {
    pub dir: String,
}

/// `pnf.ladder`: the box ladder of a symbol's daily closes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Ladder {
    pub symbol: String,
    /// From this day, YYYY-MM-DD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// `agents.log`: the agents' log, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Log {
    /// Only the entries about this symbol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// Default 200.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

/// `programs.show`: a program, its versions, gates and decisions on a symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Program {
    /// NAME or NAME@VERSION.
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

/// `gates.scenarios`: a strategy through the scenarios.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Strategy {
    /// Default pnf_trend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<String>,
}

/// `gates.simulation` and `gates.shadow`: a strategy on a symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyOn {
    pub symbol: String,
    /// Default pnf_trend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<String>,
    /// From this day, YYYY-MM-DD; the simulation only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// `search.shapes`: the stretches most like a symbol's newest one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Shapes {
    pub symbol: String,
    /// Default 12.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k: Option<usize>,
}

/// `search.analogues`: stretches of other symbols like a symbol's newest finished one by a
/// moment, with what followed each only when known by then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Analogues {
    pub symbol: String,
    /// The moment, epoch ms; now when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of_ms: Option<i64>,
    /// Default 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k: Option<usize>,
}

/// Which accounts the kill switch acts on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Accounts {
    /// The only one configured; an error when there are several.
    TheOnly,
    Named(String),
    All,
}

/// `orders.halt`: the kill switch on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Halt {
    pub accounts: Accounts,
    pub reason: String,
}

/// `orders.resume`: the kill switch off, by the user's typed words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Resume {
    /// One account; every account when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// What the user typed: RESUME ALL, or the account's name.
    pub typed: String,
}

/// `keys.set`: a key into the macOS Keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Key {
    pub name: String,
    pub value: String,
}

/// `market.realtime` and `market.snapshots`: symbols for the feed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Symbols {
    pub symbols: Vec<String>,
}
