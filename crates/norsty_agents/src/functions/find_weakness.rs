//! `find_weakness`: the analyst. Over a strategy's closed trades, grouped by code, it finds
//! where the strategy loses and writes hypotheses, each to be tested on another period as a
//! trial. It never changes a strategy: the user and Claude do.

use crate::lfn::golden::Case;
use crate::lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{READING, said};

/// One group of trade cards.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CardGroup {
    /// Such as `ended in 2022` or `held up to a month`.
    pub group: String,
    pub trades: usize,
    pub mean_return_pct: f64,
    pub hit_rate: f64,
    /// Dollars won or lost by the group.
    pub profit: f64,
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
            version: 2,
            class: ModelClass::Smart,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: READING,
            retries: 2,
        }
    }

    fn prompt(&self, input: &CardSummary) -> Prompt {
        Prompt {
            system: "You analyse a strategy's closed trades, grouped by code: by the year they ended and by how long they were held. Find where it loses: groups with a poor mean, a low hit rate or most of the lost money. Write at most three hypotheses, each a concrete rule change and a test on another period judged by a criterion fixed now. Small groups are noise: say so rather than build on them.".into(),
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
            strategy: "momentum (lookback=231 skip=21 top=10)".into(),
            run: "100 US stocks, 2018 to 2023".into(),
            groups: vec![
                CardGroup {
                    group: "held over 60 days".into(),
                    trades: 60,
                    mean_return_pct: 14.0,
                    hit_rate: 0.66,
                    profit: 61_000.0,
                },
                CardGroup {
                    group: "held up to 30 days".into(),
                    trades: 180,
                    mean_return_pct: -3.1,
                    hit_rate: 0.36,
                    profit: -42_000.0,
                },
            ],
        },
        expect: |w| {
            let named = |text: &str| {
                let text = text.to_lowercase();
                ["30", "short", "month", "quick"].iter().any(|word| text.contains(word))
            };
            if w.hypotheses.iter().any(|h| named(&h.weakness)) {
                Ok(())
            } else {
                Err("the short trades were not named".into())
            }
        },
    }]
}
