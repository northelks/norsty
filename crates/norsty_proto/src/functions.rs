//! What a strategy asks a function agent and what it gets back. A function agent is a model
//! call with the signature of a Rust function: a typed question, a typed answer, checked
//! before anybody sees it. The types are here because three crates share them: the strategy
//! that asks, the function that answers and the Terminal that shows both.
//!
//! A question names no stock and no day. A model has read the news of the years a test runs
//! over, so a question it could recognise would be one it could answer from memory.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `read_market`'s question: the state of a group of stocks at a close, in whole percents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Breadth {
    /// Stocks above their own 200-day average, percent of the group.
    pub above_average_pct: i32,
    /// The middle stock's return over the last month.
    pub month_return_pct: i32,
    /// The middle stock's return over the last quarter.
    pub quarter_return_pct: i32,
    /// The middle stock's daily volatility of the last month, percent of its usual one.
    pub volatility_of_usual_pct: i32,
    /// How far the group in equal parts stands under its high of the past year, 0 or below.
    pub under_high_pct: i32,
}

/// How much of the capital belongs in stocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Stance {
    /// All of it.
    Full,
    /// Half of it.
    Half,
    /// None: wait in cash.
    Cash,
}

impl Stance {
    /// The share of the capital, 0 to 1.
    #[must_use]
    pub const fn share(self) -> f64 {
        match self {
            Self::Full => 1.0,
            Self::Half => 0.5,
            Self::Cash => 0.0,
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Half => "half",
            Self::Cash => "cash",
        }
    }
}

/// `read_market`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Posture {
    pub stance: Stance,
    /// One sentence that names the figures it rests on.
    pub why: String,
}

/// A stock that fell inside a rising year, without its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Dip {
    /// A letter that stands for the stock.
    pub id: String,
    /// Its return over the last ten days, negative.
    pub fall_pct: i32,
    /// Its return over the past year.
    pub year_return_pct: i32,
    /// How far it stands above its 200-day average.
    pub above_average_pct: i32,
    /// Its volatility a year.
    pub volatility_pct: i32,
    /// Its volume of the last ten days, percent of the usual one.
    pub volume_of_usual_pct: i32,
}

/// `pick_dips`'s question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Dips {
    /// How many may be picked at most.
    pub most: usize,
    pub candidates: Vec<Dip>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Pick {
    /// The letter of a candidate.
    pub id: String,
    /// One short sentence.
    pub why: String,
}

/// `pick_dips`'s answer: none when no dip looks worth buying.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Picks {
    pub picks: Vec<Pick>,
}
