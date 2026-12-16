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
    /// One to four facts of the charts the lesson rests on, each in the book's terms: the
    /// pattern, a column's length in boxes, where price stood against the 45° line, a count.
    pub facts: Vec<String>,
    /// One sentence a researcher can act on next time.
    pub lesson: String,
    /// What a later chart would show if the lesson holds, so it can be confirmed or refuted.
    pub test: String,
}

impl Lesson {
    /// The lesson as it is kept and read: the sentence, its facts and its test.
    #[must_use]
    pub fn text(&self) -> String {
        format!("{} Rests on: {}. Test: {}", self.lesson, self.facts.join("; "), self.test)
    }
}

/// Words of the book one of a lesson's facts must use: without any, it is no chart fact.
const CHART_WORDS: [&str; 16] = [
    "column", "box", "top", "bottom", "line", "45", "double", "triple", "multiple", "count",
    "signal", "catapult", "trap", "pole", "breakout", "reversal",
];

#[derive(Debug, Clone, Copy, Default)]
pub struct WriteLesson;

impl Lfn for WriteLesson {
    type Input = Audit;
    type Output = Lesson;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "write_lesson",
            version: 3,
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
                "{BOOK} You audit a thesis that came due. Compare what it said with what the chart did between the two readings, name the cause (trend_followed, reversal, noise, too_early or misread) list the one to four facts of the charts it rests on in the book's terms (the pattern, a column's length in boxes, where price stood against the 45-degree line, a count), write one lesson a researcher can act on next time, about the chart, not about luck, and say what a later chart would show if the lesson holds. No advice that fits every chart, such as reassessing the trend or confirming the pattern. A move under two boxes either way is noise."
            ),
            user: serde_json::to_string_pretty(input).unwrap_or_default(),
        }
    }

    /// The cause must fit the facts, by rule: a move under two boxes is noise; a confirmed
    /// thesis is a trend that went on; an invalidated one is anything but that.
    /// The lesson names chart facts and a test.
    fn check(&self, input: &Audit, output: &Lesson) -> Result<(), String> {
        said("lesson", &output.lesson)?;
        said("test", &output.test)?;
        if output.facts.is_empty() || output.facts.len() > 4 {
            return Err(format!("{} facts: name one to four", output.facts.len()));
        }
        let chart_fact = output.facts.iter().any(|fact| {
            let fact = fact.to_lowercase();
            CHART_WORDS.iter().any(|word| fact.contains(word))
        });
        if !chart_fact {
            return Err("no fact names the chart in the book's terms".to_owned());
        }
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
        analogues: Vec::new(),
    };
    vec![
        Case {
            name: "a flat outcome is noise",
            input: Audit {
                direction: "up".into(),
                claim: "a double top breakout above the bullish line goes on".into(),
                then: chart("O4 X5 O3 X6"),
                now: chart("O4 X5 O3 X6 O3 X4"),
                moved_boxes: 0.4,
                verdict: "invalidated".into(),
            },
            expect: |o| {
                if o.cause == Cause::Noise { Ok(()) } else { Err(format!("{:?}", o.cause)) }
            },
        },
        Case {
            name: "a failed breakout names its column and its test",
            input: Audit {
                direction: "up".into(),
                claim: "a triple top breakout by one box above the bullish line goes on".into(),
                then: chart("X5. O3. X5= O3= X6>"),
                now: chart("X5. O3. X5= O3= X6> O7< X2< O4<"),
                moved_boxes: -6.0,
                verdict: "invalidated".into(),
            },
            expect: |o| {
                let all = format!("{} {}", o.facts.join(" "), o.lesson).to_lowercase();
                if !matches!(o.cause, Cause::Reversal | Cause::Misread) {
                    Err(format!("{:?}", o.cause))
                } else if !(all.contains("one box")
                    || all.contains("1 box")
                    || all.contains("triple"))
                {
                    Err(format!("names neither the triple top nor its one-box breakout: {all}"))
                } else {
                    Ok(())
                }
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audit() -> Audit {
        golden().remove(1).input
    }

    fn lesson(facts: &[&str]) -> Lesson {
        Lesson {
            cause: Cause::Reversal,
            facts: facts.iter().map(|f| (*f).to_owned()).collect(),
            lesson: "A one-box triple top breakout failed.".to_owned(),
            test: "The next one-box breakout falls back into its pattern.".to_owned(),
        }
    }

    #[test]
    fn a_platitude_without_chart_facts_is_refused() {
        let check = |l: &Lesson| WriteLesson.check(&audit(), l);
        assert!(check(&lesson(&["reassess and confirm"])).is_err());
        assert!(check(&lesson(&[])).is_err());
        assert!(check(&lesson(&["a triple top broken by one box", "a 7-box O column"])).is_ok());
        let mut untested = lesson(&["a triple top"]);
        untested.test = " ".to_owned();
        assert!(check(&untested).is_err());
    }

    #[test]
    fn the_kept_text_carries_facts_and_test() {
        let text = lesson(&["a triple top", "a 7-box O column"]).text();
        assert!(text.contains("Rests on: a triple top; a 7-box O column."), "{text}");
        assert!(text.ends_with("Test: The next one-box breakout falls back into its pattern."));
    }
}
