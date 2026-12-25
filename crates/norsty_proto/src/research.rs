//! The ledger of everything tried.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
    pub worlds: Vec<String>,
    pub best: Option<Best>,
    pub last_at: Option<i64>,
    /// The deflated Sharpe of the best as the tries added up.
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

/// What the best of a family is worth at one count of its tries: the best per-bar Sharpe so
/// far, the best luck alone would give among that many, and the chance the best beats luck
/// (the deflated Sharpe, with normal returns assumed: the ledger keeps no moments).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CurvePoint {
    pub tries: u64,
    pub best_sharpe: f64,
    pub luck_sharpe: f64,
    pub deflated: Option<f64>,
}
