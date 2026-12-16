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
        analogues: Vec::new(),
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

/// The charts of the flip eval (book ch. 6): the golden inputs and blind views of
/// synthetic series (waves on a drift, up and down, calm and wild). The eval asks for each
/// chart and its flip; a reader without a bias gives mirrored directions.
#[must_use]
pub fn flip_charts() -> Vec<BlindChart> {
    let mut charts: Vec<BlindChart> = golden().into_iter().map(|c| c.input).collect();
    for k in 0..10u32 {
        let (k, drift) = (f64::from(k), if k % 2 == 0 { 0.0008 } else { -0.0008 });
        let closes: Vec<f64> = (0..500u32)
            .map(|i| {
                let x = f64::from(i);
                let wave = 0.06 * (x * (0.08 + 0.02 * k)).sin() + 0.03 * (x * 0.37 + k).cos();
                100.0 * (1.0 + wave) * (1.0 + drift * (1.0 + k / 5.0)).powf(x)
            })
            .collect();
        if let Some(view) =
            crate::blind::chart(&closes, 1.0, 3).and_then(|c| BlindChart::of(&c, 1.0, 24, 6))
        {
            charts.push(view);
        }
    }
    charts
}

/// The direction a reading of the flipped chart must give.
#[must_use]
pub const fn mirrored(d: Direction) -> Direction {
    match d {
        Direction::Up => Direction::Down,
        Direction::Down => Direction::Up,
        Direction::Flat => Direction::Flat,
    }
}
