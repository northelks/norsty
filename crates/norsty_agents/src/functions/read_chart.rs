//! `read_chart`: which way a blind chart leans over the next stretch (agent A of the pilot,
//! now a function).

use norsty_lfn::golden::Case;
use norsty_lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{BOOK, READING, probability, said};
use crate::blind::BlindChart;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    Down,
    Flat,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Reading {
    pub direction: Direction,
    /// How sure, 0..1.
    pub confidence: f64,
    /// One or two sentences: the evidence on the chart.
    pub reason: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ReadChart;

impl Lfn for ReadChart {
    type Input = BlindChart;
    type Output = Reading;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "read_chart",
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
                "{BOOK} Say which way price is more likely to move over the next twenty bars: up, down or flat, how sure you are, and the evidence."
            ),
            user: input.text(),
        }
    }

    fn check(&self, _input: &BlindChart, output: &Reading) -> Result<(), String> {
        probability("confidence", output.confidence)?;
        said("reason", &output.reason)
    }
}

fn chart(tokens: &str, events: &[(usize, &str, &str)], trend: &str) -> BlindChart {
    BlindChart {
        box_bp: 100,
        reversal: 3,
        tokens: tokens.split(' ').map(str::to_owned).collect(),
        events: events.iter().map(|(b, p, s)| (*b, (*p).to_owned(), (*s).to_owned())).collect(),
        trend: trend.to_owned(),
    }
}

/// Plain cases any reader of the book gets right.
#[must_use]
pub fn golden() -> Vec<Case<ReadChart>> {
    vec![
        Case {
            name: "rising tops, a fresh triple top above a bull line",
            input: chart(
                "X4. O3. X5> O3> X6> O3> X5< O3= X8> O3> X7< O3= X9>",
                &[(4, "Double", "buy"), (0, "Triple", "buy")],
                "bull",
            ),
            expect: |r| match r.direction {
                Direction::Up => Ok(()),
                Direction::Down | Direction::Flat => Err(format!("{:?}", r.direction)),
            },
        },
        Case {
            name: "falling bottoms, a fresh triple bottom below a bear line",
            input: chart(
                "O4. X3. O5< X3< O6< X3< O5> X3= O8< X3< O7> X3= O9<",
                &[(4, "Double", "sell"), (0, "Triple", "sell")],
                "bear",
            ),
            expect: |r| match r.direction {
                Direction::Down => Ok(()),
                Direction::Up | Direction::Flat => Err(format!("{:?}", r.direction)),
            },
        },
    ]
}
