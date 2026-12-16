//! The research tools: `norsty data atlas | ledger | search`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `research.atlas`: the atlas report as `norsty atlas` wrote it (rows sorted by the
/// held-out mean), or `{missing}` before the first run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Atlas {
    Missing { missing: String },
    Report(Value),
}

/// `research.ledger`: the trial ledger by family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Ledger {
    pub trials: u64,
    pub families: Vec<Family>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Family {
    pub family: String,
    pub trials: u64,
    pub line_of_versions: u64,
    pub worlds: Vec<String>,
    pub best: Option<Best>,
    pub last_at: Option<i64>,
    /// The deflated Sharpe of the best as the tries added up (`research.family_curve`).
    #[serde(default)]
    pub curve: Vec<CurvePoint>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Best {
    pub params: String,
    pub symbol: String,
    pub sharpe: f64,
    #[serde(rename = "return")]
    pub total_return: f64,
    pub trades: u64,
}

/// `search.shapes`: the stretches most like a symbol's last one, with what followed each
/// as known by `as_of`, and their bars for drawing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Search {
    pub symbol: String,
    pub as_of: String,
    pub query: String,
    pub mode: String,
    pub hits: Vec<Hit>,
    pub mean_ret_known: Option<f64>,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows: Option<Vec<Window>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub horizon_bars: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Hit {
    pub symbol: String,
    pub date: String,
    pub score: f64,
    pub words: String,
    /// What followed, only when it was known by the query's moment.
    #[serde(rename = "ret")]
    pub return_fraction: Option<f64>,
}

/// The bars of the query's stretch or of a hit's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Window {
    #[serde(flatten)]
    pub of: WindowOf,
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
    /// The bar of the window where the stretch ends.
    pub at: u64,
}

/// Whose stretch a window shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WindowOf {
    /// The query's own stretch (`query` is always true).
    Query {
        symbol: String,
        date: String,
        query: bool,
    },
    Hit(Hit),
}

/// `search.analogues`: a stretch of another symbol most like a symbol's newest finished one
/// by a moment, and what followed it, only when that was known by the moment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Analogue {
    pub symbol: String,
    /// The day the stretch became known (its next column started).
    pub date: String,
    pub score: f64,
    /// The stretch's columns as tokens, oldest first.
    pub tokens: Vec<String>,
    /// The close twenty bars after the stretch against the close then, less one.
    pub return_fraction: Option<f64>,
}

/// `search.events`: an event study's question (plan Q1): which events, known by when.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EventStudy {
    /// double, triple, multiple, semicatapult.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// buy or sell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
    /// open_long, close_long, open_short, close_short, none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stance: Option<String>,
    /// Only events whose best open count's reward:risk is at least this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_reward_risk: Option<f64>,
    /// Leave out minor signals (a column to the left still at their level).
    #[serde(default)]
    pub major_only: bool,
    /// The moment, epoch ms; now when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of_ms: Option<i64>,
}

/// What an event study found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EventStudyFound {
    pub events: usize,
    /// Events whose outcome was known by the moment.
    pub with_outcome: usize,
    /// Their mean return twenty bars on, and the share that rose (fell, for sells).
    pub mean_ret: Option<f64>,
    pub hit_rate: Option<f64>,
    /// Events per symbol, most first.
    pub by_symbol: Vec<(String, usize)>,
}

/// `programs.similar`: a stored program close in meaning to a text (plan Q2): what a writer
/// reads before writing a variant, so it does not try again what was tried.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SimilarProgram {
    /// `name@version`.
    pub program: String,
    /// The program in English (`norsty_dsl::explain`).
    pub explain: String,
    /// What it does apart from how it is written (`norsty_dsl::identity`).
    pub identity: String,
    /// The thesis it was written for.
    pub thesis: String,
    /// How far its rules are from the source asked about (0 the same, 1 nothing in common),
    /// when one was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<f64>,
}

/// `programs.similar`'s question.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SimilarProgramsArgs {
    pub text: String,
    /// Default 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k: Option<usize>,
    /// Only programs stored by this moment, epoch ms; all when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of_ms: Option<i64>,
    /// A draft program: then the nearest by its rules come first (plan Q2), each with its
    /// distance, and the meaning of `text` breaks ties.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// `search.shape_map`: the shapes known by a moment laid out on a plane (plan Q6), each with
/// what followed it only when known by then; for the shape map (V1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ShapeMap {
    /// The share of the shapes' variance the two axes keep.
    pub explained: f64,
    pub points: Vec<MapPoint>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MapPoint {
    pub symbol: String,
    pub date: String,
    pub x: f64,
    pub y: f64,
    /// The close twenty bars later against the close then, less one, when known by then.
    pub return_fraction: Option<f64>,
}

/// `search.shape_map`'s question.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ShapeMapArgs {
    /// The moment, epoch ms; now when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of_ms: Option<i64>,
    /// How many of the newest shapes, default 2000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<usize>,
}

/// `research.family_curve`: what the best of a family is worth as its tries add up (plan V5):
/// at each count of tries, the best per-bar Sharpe so far, the best luck alone would give
/// among that many, and the chance the best beats luck (the deflated Sharpe, with normal
/// returns assumed: the ledger keeps no moments).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FamilyCurve {
    pub family: String,
    pub points: Vec<CurvePoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CurvePoint {
    pub tries: u64,
    pub best_sharpe: f64,
    pub luck_sharpe: f64,
    pub deflated: Option<f64>,
}

/// `research.family_curve`'s question.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FamilyCurveArgs {
    pub family: String,
}

/// `research.breadth`: market breadth over the store's own universe (chapter 9), a value a
/// trading day: the share of members with a state that are bullish, in percent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Breadth {
    /// The members' box, in percent (3-box, close only): the line's sensitivity.
    pub box_pct: f64,
    pub members: u64,
    /// Always `biased` here: the universe is today's, with no history of membership, so
    /// members that left the market are missing and the line leans bullish.
    pub survivorship: String,
    /// The days, epoch seconds, oldest first.
    #[serde(rename = "t")]
    pub time: Vec<i64>,
    /// The last basic signal was a buy.
    pub bullish_percent: Vec<Option<f64>>,
    /// The price stands above a bullish main line.
    pub bullish_trend_percent: Vec<Option<f64>>,
    /// The current column is of Xs.
    pub x_column_percent: Vec<Option<f64>>,
}

/// `research.breadth`'s question.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BreadthArgs {
    /// The members' box in percent, default 2 (the chapter's usual for an index).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_pct: Option<f64>,
    /// The newest days to answer with, default 750 (the line is computed over all).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<usize>,
}
