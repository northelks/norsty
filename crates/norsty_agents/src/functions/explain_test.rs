//! `explain_test`: the tutor. It says what a strategy's test shows to someone who programs
//! but is new to quantitative trading: in plain words, term by term, and what to look at next.

use crate::lfn::golden::Case;
use crate::lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::draft_finding::StudySummary;
use super::{READING, said};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Term {
    pub term: String,
    /// What it is and what its value here says, in a sentence or two.
    pub meaning: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Explanation {
    /// Did it do better than simply holding the group, and is that believable?
    pub short: String,
    pub terms: Vec<Term>,
    /// One thing to look at or try next, and why.
    pub next: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ExplainTest;

impl Lfn for ExplainTest {
    type Input = StudySummary;
    type Output = Explanation;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "explain_test",
            version: 1,
            class: ModelClass::Smart,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: READING,
            retries: 2,
        }
    }

    fn prompt(&self, input: &StudySummary) -> Prompt {
        Prompt {
            system: "You are a patient teacher of quantitative trading. Your reader programs well and is new to trading. Explain the test of a strategy below: first in short whether it did better than holding its group of stocks in equal parts and whether that can be believed, then the two to five terms that matter most here, each with what its value says, then one next step. Use only the figures given; never work out a new one. A higher return with deeper falls is not simply better: compare the Sharpe ratios and the falls. Give no advice to buy or sell.".into(),
            user: serde_json::to_string_pretty(input).unwrap_or_default(),
        }
    }

    fn check(&self, _input: &StudySummary, output: &Explanation) -> Result<(), String> {
        said("short", &output.short)?;
        said("next", &output.next)?;
        if !(2..=5).contains(&output.terms.len()) {
            return Err(format!("{} terms, two to five wanted", output.terms.len()));
        }
        output.terms.iter().try_for_each(|t| said("meaning", &t.meaning))
    }
}

#[must_use]
pub fn golden() -> Vec<Case<ExplainTest>> {
    vec![Case {
        name: "more return with a lower Sharpe is not called better",
        input: super::draft_finding::weak_momentum(),
        expect: |e| {
            let all = format!("{} {}", e.short, e.next).to_lowercase();
            if all.contains("risk") || all.contains("sharpe") || all.contains("fall") {
                Ok(())
            } else {
                Err(format!("the risk is not named: {}", e.short))
            }
        },
    }]
}
