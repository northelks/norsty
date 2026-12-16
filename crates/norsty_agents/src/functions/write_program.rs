//! `write_program`: the writing agent (plan R5). From a thesis it writes a strategy program
//! in the Terminal's DSL, under the given name and version. It answers in the DSL itself
//! (a grammar, not JSON), so a local model decodes under the grammar and cannot break the
//! syntax; the check runs the compiler, and its errors go back to the model with the next
//! try (compiler in the loop, bounded by the retries). It reads no market data, no news
//! and nothing of the held-out period: only the thesis, the version it changes and the
//! notes the gates left on the agents' period.

use norsty_lfn::golden::Case;
use norsty_lfn::{Budget, InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::BOOK;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WriteRequest {
    /// The program's name, to be used exactly (`"pnf-trend"`).
    pub name: String,
    /// Its version, to be used exactly.
    pub version: u32,
    /// What the program is to test.
    pub thesis: String,
    /// The version this one changes, if any.
    pub previous: Option<String>,
    /// What the gates said of earlier versions on the agents' period, and lessons.
    pub notes: Vec<String>,
}

/// A program's text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Written {
    pub source: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct WriteProgram;

impl Lfn for WriteProgram {
    type Input = WriteRequest;
    type Output = Written;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "write_program",
            // 2: the prompt knows the exits, conditions and informing charts of Norsty Lisp
            // v1 (plans N4, N7). 3: and the relative-strength chart against a benchmark (N3).
            version: 3,
            class: ModelClass::Smart,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: Budget {
                output_tokens: 1500,
                usd: 1.5,
                wall: std::time::Duration::from_secs(300),
            },
            retries: 3,
        }
    }

    fn prompt(&self, input: &WriteRequest) -> Prompt {
        Prompt {
            system: format!(
                "{BOOK} You write trading strategies as programs in the Terminal's strategy DSL: S-expressions on a P&F chart, long only. A program states intents (enter, exit, the stop); it never places orders. Rules the checker enforces: the forms come in the order version, chart, entry, exit (any number), stop, risk; the box is fixed (box-pct or box-points), the reversal 1 to 5; a long enters on a buy signal or a new X column and exits on a sell signal, a new O column, (on-target) (the target of the best count open at entry), (after-columns N) or (on-line-break) (the bullish 45° line standing at entry breaks); conditions may also ask the book's facts: (min-reward-risk N), (level-held N), (major), (fulcrum), (line-strength N), (counter-hit-rate X), (parabolic-up), (averages-up FAST SLOW), (squeeze), (count-cluster PCT), (low-risk), (above-trend-line), (match (seq ...)); after the chart a program may declare informing charts of the same bars, (inform \"NAME\" (box-pct N) (reversal N) (method close)), and ask (trend-up \"NAME\") or (trend-down \"NAME\") of them; it may declare one benchmark, (relative \"SPY\"), and ask (rs-buy), (rs-sell) or (rs-rising) of its relative-strength chart (the stock against the benchmark); a stop is required, written from columns of the chart, and the position is sized so that max-risk-pct (at most 1) of equity is at risk down to it; prices move by boxes, never by bare numbers; a comment starts with ';'. Write the simplest program that tests the thesis, with a comment line saying what it tests. Use the name and the version given, exactly. Two examples that check:\n\n{}\n{}",
                norsty_dsl::EXAMPLE,
                norsty_dsl::EXAMPLE_V1
            ),
            user: serde_json::to_string_pretty(input).unwrap_or_default(),
        }
    }

    fn check(&self, input: &WriteRequest, output: &Written) -> Result<(), String> {
        let program = norsty_dsl::parse(&output.source).map_err(|e| {
            format!("the program does not check:\n{}", norsty_dsl::render(&output.source, &e))
        })?;
        if program.name != input.name || program.version != input.version {
            return Err(format!(
                "the program is \"{}\" version {}, it must be \"{}\" version {}",
                program.name, program.version, input.name, input.version
            ));
        }
        Ok(())
    }

    fn grammar(&self) -> Option<&'static str> {
        Some(norsty_dsl::GRAMMAR)
    }

    fn from_text(&self, text: &str) -> Result<Written, String> {
        // A model may still wrap the program in a fence or a sentence: keep the comments
        // before the first form and everything to the last ')'.
        let body = text
            .trim()
            .trim_start_matches("```lisp")
            .trim_start_matches("```")
            .trim_end_matches("```");
        let start = body.find(['(', ';']).ok_or("no program in the answer")?;
        let end = body.rfind(')').ok_or("no program in the answer")?;
        (end > start)
            .then(|| Written { source: format!("{}\n", body[start..=end].trim()) })
            .ok_or_else(|| "no program in the answer".to_owned())
    }
}

fn uses(source: &str, what: &str) -> Result<(), String> {
    if source.contains(what) { Ok(()) } else { Err(format!("the program does not use {what}")) }
}

#[must_use]
pub fn golden() -> Vec<Case<WriteProgram>> {
    let ask = |name: &str, thesis: &str| WriteRequest {
        name: name.to_owned(),
        version: 1,
        thesis: thesis.to_owned(),
        previous: None,
        notes: Vec::new(),
    };
    vec![
        Case {
            name: "a triple top breakout above the trend line",
            input: ask(
                "triple-up",
                "Long on a triple top breakout while the main 45-degree support line stands; out on a double bottom sell or at a stop a box under the last O column; 0.5% at risk.",
            ),
            expect: |o| {
                uses(&o.source, "triple").and_then(|()| uses(&o.source, "above-trend-line"))
            },
        },
        Case {
            name: "a token pattern after a deep pullback",
            input: ask(
                "deep-pullback",
                "Long on a new X column right after an O column of 5 to 9 boxes that followed an X column of 6 boxes or more; out on a new O column; stop a box under the deep O column; 1% at risk.",
            ),
            expect: |o| uses(&o.source, "(match").and_then(|()| uses(&o.source, "on-column")),
        },
        Case {
            name: "a trailing stop under each new X column",
            input: ask(
                "trend-trail",
                "Long on a double top breakout; the stop starts a box under the last O column and rises to a box under each new O column's low when a new X column starts; 0.5% at risk.",
            ),
            expect: |o| uses(&o.source, "(trail"),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_passes_its_own_check_and_text_is_cut_from_a_fence() {
        let input = WriteRequest {
            name: "pnf-trend".into(),
            version: 1,
            thesis: String::new(),
            previous: None,
            notes: Vec::new(),
        };
        let fenced = format!("Here it is:\n```lisp\n{}```", norsty_dsl::EXAMPLE);
        let written = WriteProgram.from_text(&fenced).unwrap();
        assert!(WriteProgram.check(&input, &written).is_ok(), "{}", written.source);
        let wrong = WriteRequest { version: 2, ..input };
        assert!(WriteProgram.check(&wrong, &written).unwrap_err().contains("version 2"));
    }
}

#[cfg(test)]
mod loop_tests {
    use std::sync::Arc;

    use norsty_lfn::cache::{Cache, Mode};
    use norsty_lfn::model::Scripted;
    use norsty_lfn::{ModelClass, Runner};

    use super::*;

    #[tokio::test]
    async fn a_compiler_error_goes_back_to_the_model_and_the_fix_is_kept() {
        let broken = norsty_dsl::EXAMPLE.replace("(boxes 1)", "1");
        let model = Arc::new(Scripted::new([broken, norsty_dsl::EXAMPLE.to_owned()]));
        let runner =
            Runner::new(Cache::memory(), Mode::Auto).with_model(ModelClass::Smart, model.clone());
        let input = WriteRequest {
            name: "pnf-trend".into(),
            version: 1,
            thesis: "trend".into(),
            previous: None,
            notes: Vec::new(),
        };
        let called = runner.call(&WriteProgram, &input).await.unwrap();
        assert_eq!(called.attempts, 2);
        assert!(norsty_dsl::parse(&called.output.source).is_ok());
        let asked = model.asked();
        assert!(
            asked[0].grammar.is_some() && asked[0].schema.is_none(),
            "a grammar, not a JSON schema"
        );
        let feedback = &asked[1].messages.last().unwrap().content;
        assert!(feedback.contains("is not a count of boxes"), "{feedback}");
    }
}
