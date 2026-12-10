//! `find_weakness`: the analyst (plan L7, E). Over the summary of a strategy's trade cards
//! (by code: grouped by entry signal and exit reason, with MAE, MFE and results) it finds
//! where the strategy loses and writes hypotheses, each to be tested on another period as a
//! trial. It never changes a strategy: the user and Claude do.

use norsty_lfn::golden::Case;
use norsty_lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{BOOK, READING, said};

/// One group of trade cards.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CardGroup {
    /// Such as `entry Double Buy, exit reversal signal`.
    pub group: String,
    pub trades: usize,
    pub mean_return_pct: f64,
    pub hit_rate: f64,
    pub mean_mae_pct: f64,
    pub mean_mfe_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CardSummary {
    pub strategy: String,
    /// Where it ran: symbols, period, world.
    pub run: String,
    pub groups: Vec<CardGroup>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Hypothesis {
    /// The weakness, read from the groups.
    pub weakness: String,
    /// A change to test, stated as a rule.
    pub change: String,
    /// How the test would be judged, decided now.
    pub test: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Weaknesses {
    pub hypotheses: Vec<Hypothesis>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FindWeakness;

impl Lfn for FindWeakness {
    type Input = CardSummary;
    type Output = Weaknesses;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "find_weakness",
            version: 1,
            class: ModelClass::Smart,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: READING,
            retries: 2,
        }
    }

    fn prompt(&self, input: &CardSummary) -> Prompt {
        Prompt {
            system: format!(
                "{BOOK} You analyse a strategy's trades, grouped by code. Find where it loses: groups with a poor mean, a large MAE against a small MFE (stops or entries), exits that give back the MFE. Write at most three hypotheses, each a concrete rule change and a test on another period judged by a criterion fixed now. Small groups are noise: say so rather than build on them."
            ),
            user: serde_json::to_string_pretty(input).unwrap_or_default(),
        }
    }

    fn check(&self, _input: &CardSummary, output: &Weaknesses) -> Result<(), String> {
        if output.hypotheses.is_empty() || output.hypotheses.len() > 3 {
            return Err(format!("{} hypotheses, one to three wanted", output.hypotheses.len()));
        }
        output.hypotheses.iter().try_for_each(|h| {
            said("change", &h.change)?;
            said("test", &h.test)
        })
    }
}

#[must_use]
pub fn golden() -> Vec<Case<FindWeakness>> {
    vec![Case {
        name: "the losing group is the one named",
        input: CardSummary {
            strategy: "pnf_trend".into(),
            run: "SPY QQQ IWM 2010-2022, history".into(),
            groups: vec![
                CardGroup {
                    group: "entry Triple Buy, exit Double Sell".into(),
                    trades: 40,
                    mean_return_pct: 3.1,
                    hit_rate: 0.6,
                    mean_mae_pct: -1.5,
                    mean_mfe_pct: 5.0,
                },
                CardGroup {
                    group: "entry Double Buy, exit Double Sell".into(),
                    trades: 120,
                    mean_return_pct: -0.8,
                    hit_rate: 0.38,
                    mean_mae_pct: -3.9,
                    mean_mfe_pct: 1.2,
                },
            ],
        },
        expect: |w| {
            if w.hypotheses.iter().any(|h| {
                h.weakness.contains("Double Buy") || h.weakness.to_lowercase().contains("double")
            }) {
                Ok(())
            } else {
                Err("the double-buy group was not named".into())
            }
        },
    }]
}
