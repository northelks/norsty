//! `write_lesson`: the auditor (plan R6). A thesis came due: what it said, the blind chart
//! when it was made and when it was audited, how far the price went. It names the cause
//! and writes one lesson a researcher can use. Blind like every chart a model sees: no
//! symbol, no dates, no prices.

use norsty_lfn::golden::Case;
use norsty_lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{BOOK, SMALL, said};
use crate::blind::BlindChart;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Audit {
    /// `up` or `down`.
    pub direction: String,
    pub claim: String,
    pub then: BlindChart,
    pub now: BlindChart,
    /// The move in boxes (positive: up).
    pub moved_boxes: f64,
    /// `confirmed` or `invalidated`.
    pub verdict: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    /// The trend the thesis read went on.
    TrendFollowed,
    /// The chart turned against it.
    Reversal,
    /// The price went nowhere: a move too small to read.
    Noise,
    /// Right direction, the move came after the horizon.
    TooEarly,
    /// The thesis read the chart's pattern wrongly.
    Misread,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Lesson {
    pub cause: Cause,
    /// One sentence a researcher can act on next time.
    pub lesson: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct WriteLesson;

impl Lfn for WriteLesson {
    type Input = Audit;
    type Output = Lesson;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "write_lesson",
            version: 2,
            class: ModelClass::Fast,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: SMALL,
            retries: 3,
        }
    }

    fn prompt(&self, input: &Audit) -> Prompt {
        Prompt {
            system: format!(
                "{BOOK} You audit a thesis that came due. Compare what it said with what the chart did between the two readings, name the cause (trend_followed, reversal, noise, too_early or misread) and write one lesson a researcher can act on next time, about the chart, not about luck. A move under two boxes either way is noise."
            ),
            user: serde_json::to_string_pretty(input).unwrap_or_default(),
        }
    }

    /// The cause must fit the facts, by rule: a move under two boxes is noise; a confirmed
    /// thesis is a trend that went on; an invalidated one is anything but that.
    fn check(&self, input: &Audit, output: &Lesson) -> Result<(), String> {
        said("lesson", &output.lesson)?;
        let noise = input.moved_boxes.abs() < 2.0;
        match (noise, input.verdict.as_str(), output.cause) {
            (true, _, Cause::Noise) => Ok(()),
            (true, _, _) => Err(format!(
                "the move was {:.1} boxes, under two: the cause is noise",
                input.moved_boxes
            )),
            (false, _, Cause::Noise) => {
                Err(format!("the move was {:.1} boxes: not noise", input.moved_boxes))
            }
            (false, "confirmed", Cause::TrendFollowed) => Ok(()),
            (false, "confirmed", _) => {
                Err("the thesis was confirmed: the cause is trend_followed".to_owned())
            }
            (false, _, Cause::TrendFollowed) => {
                Err("the thesis was invalidated: the trend did not follow".to_owned())
            }
            (false, _, Cause::Reversal | Cause::TooEarly | Cause::Misread) => Ok(()),
        }
    }
}

#[must_use]
pub fn golden() -> Vec<Case<WriteLesson>> {
    let chart = |tokens: &str| BlindChart {
        box_bp: 100,
        reversal: 3,
        tokens: tokens.split(' ').map(str::to_owned).collect(),
        events: Vec::new(),
        trend: "bull".to_owned(),
    };
    vec![Case {
        name: "a flat outcome is noise",
        input: Audit {
            direction: "up".into(),
            claim: "a double top breakout above the bullish line goes on".into(),
            then: chart("O4 X5 O3 X6"),
            now: chart("O4 X5 O3 X6 O3 X4"),
            moved_boxes: 0.4,
            verdict: "invalidated".into(),
        },
        expect: |o| if o.cause == Cause::Noise { Ok(()) } else { Err(format!("{:?}", o.cause)) },
    }]
}
