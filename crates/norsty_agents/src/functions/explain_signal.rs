//! `explain_signal`: what the latest signal means on this chart and what would negate it.

use norsty_lfn::golden::Case;
use norsty_lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{BOOK, READING, said};
use crate::blind::BlindChart;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Explanation {
    /// The signal read against the trend and the columns before it.
    pub meaning: String,
    /// What on the chart would negate it, such as a reversal below a named column.
    pub negated_by: String,
    /// Whether it goes with the trend line standing.
    pub with_trend: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ExplainSignal;

impl Lfn for ExplainSignal {
    type Input = BlindChart;
    type Output = Explanation;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "explain_signal",
            version: 1,
            class: ModelClass::Smart,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: READING,
            retries: 2,
        }
    }

    fn prompt(&self, input: &BlindChart) -> Prompt {
        Prompt {
            system: format!(
                "{BOOK} Explain the most recent signal among the events: what it means here, read against the trend line and the columns before it, and what on the chart would negate it."
            ),
            user: input.text(),
        }
    }

    fn check(&self, input: &BlindChart, output: &Explanation) -> Result<(), String> {
        if input.events.is_empty() {
            return Err("the chart has no signal to explain".into());
        }
        said("meaning", &output.meaning)?;
        said("negated_by", &output.negated_by)
    }
}

#[must_use]
pub fn golden() -> Vec<Case<ExplainSignal>> {
    vec![Case {
        name: "a sell signal against a bull line",
        input: BlindChart {
            box_bp: 100,
            reversal: 3,
            tokens: "X4. O3. X6> O3> X7> O5< ".trim().split(' ').map(str::to_owned).collect(),
            events: vec![(0, "Double".into(), "sell".into())],
            trend: "bull".into(),
            analogues: Vec::new(),
        },
        expect: |e| {
            if e.with_trend {
                Err("a sell against a bull line is not with the trend".into())
            } else {
                Ok(())
            }
        },
    }]
}
