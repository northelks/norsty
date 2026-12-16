//! The gates' views of a hand-written strategy: `norsty data scenarios | sim | shadow`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One bar of a driver's run trace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Step {
    pub bar: u64,
    /// Columns on the chart after this bar, and the last one as `X7` or `O3`.
    pub columns: u64,
    pub last_column: String,
    /// The chapter-3 events that became known at this bar.
    pub events: Vec<PatternEvent>,
    /// The position in force before the bar, and the new target if it changed.
    pub position: f64,
    pub target: Option<f64>,
    pub notes: Vec<String>,
}

/// A P&F pattern event as the trace carries it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PatternEvent {
    /// The pattern: a name, or an object for patterns with fields.
    pub pattern: Value,
    pub side: String,
    pub column: u64,
    pub level: i64,
    /// The bar it became known at.
    pub bar: u64,
    pub context: Option<String>,
    pub triangle: Option<String>,
    pub resistance_left: Option<i64>,
}

/// `gates.scenarios`: every synthetic case of a strategy run through its driver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Scenarios {
    pub strategy: String,
    pub passed: u64,
    pub cases: Vec<Case>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Case {
    pub name: String,
    pub tokens: String,
    /// `steady` or `gap`.
    pub arrival: String,
    pub ok: bool,
    pub error: Option<String>,
    /// The closes, absent when the case does not build.
    #[serde(rename = "c", default, skip_serializing_if = "Option::is_none")]
    pub close: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decisions: Option<Vec<Decision>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<Step>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Decision {
    pub bar: u64,
    pub target: f64,
}

/// `gates.simulation`: one strategy's run on a symbol, with what the as-of slider needs.
/// The bars come raw with their splits, so a client adjusts them only for the splits known
/// at its bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Simulation {
    pub strategy: String,
    pub symbol: String,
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
    pub chart: ChartSpec,
    /// `[bar, ratio]`.
    pub splits: Vec<(u64, f64)>,
    pub equity: Vec<f64>,
    pub bench: Vec<f64>,
    pub drawdown: Vec<f64>,
    pub fills: Vec<Fill>,
    pub trades: Vec<Trade>,
    pub steps: Vec<Step>,
    pub metrics: Metrics,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChartSpec {
    #[serde(rename = "box")]
    pub box_size: f64,
    pub reversal: i64,
    pub method: String,
    pub scale: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Fill {
    pub bar: u64,
    pub qty: f64,
    pub price: f64,
    pub fees: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Trade {
    pub entry_bar: u64,
    pub exit_bar: u64,
    #[serde(rename = "ret")]
    pub return_fraction: f64,
    #[serde(rename = "pl")]
    pub profit: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Metrics {
    pub trades: u64,
    pub total_return: f64,
    pub sharpe: f64,
    pub max_drawdown: f64,
    pub exposure: f64,
    pub win_rate: f64,
    pub fees: f64,
}

/// `gates.shadow`: the simulation's decisions over the last bars against the shadow
/// agent's and the paper account's, each marked when the other side has it too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Shadow {
    pub strategy: String,
    pub symbol: String,
    pub from: i64,
    pub to: i64,
    pub slack_days: i64,
    pub sim: Vec<ShadowRow>,
    pub shadow: Vec<ShadowRow>,
    pub paper: Vec<ShadowRow>,
    pub paper_note: Option<String>,
    pub live_started: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ShadowRow {
    #[serde(rename = "t")]
    pub time: i64,
    pub target: f64,
    pub matched: bool,
    /// The fill price, on the paper track only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
}
