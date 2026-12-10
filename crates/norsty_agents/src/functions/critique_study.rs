//! `critique_study`: the critic (plan L7, D). It reads a study's method and a drafted
//! finding and looks for overfitting, look-ahead, survivorship, missing costs and thin
//! samples; it asks for a kill criterion before any run.

use norsty_lfn::golden::Case;
use norsty_lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::draft_finding::{Finding, StudySummary};
use super::{BOOK, READING, said};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Draft {
    pub study: StudySummary,
    pub finding: Finding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Flaw {
    Overfitting,
    LookAhead,
    Survivorship,
    Costs,
    ThinSample,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Issue {
    pub flaw: Flaw,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Judgement {
    /// The finding may go into the report as drafted.
    Accept,
    /// It needs another period or a sharper kill criterion first.
    Revise,
    /// The evidence does not carry it.
    Reject,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Critique {
    pub judgement: Judgement,
    pub issues: Vec<Issue>,
    /// The kill criterion the critic asks for (the draft's, sharpened, or a new one).
    pub kill_criterion: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CritiqueStudy;

impl Lfn for CritiqueStudy {
    type Input = Draft;
    type Output = Critique;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "critique_study",
            version: 1,
            class: ModelClass::Smart,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: READING,
            retries: 2,
        }
    }

    fn prompt(&self, input: &Draft) -> Prompt {
        Prompt {
            system: format!(
                "{BOOK} You are the critic of a study. Look for overfitting (many tries, the best reported), look-ahead (anything known after the bar), survivorship (a universe of today's symbols), costs left out and thin samples. Accept only what the held-out figures and the trial count support. Always state a kill criterion fixed before the next run."
            ),
            user: serde_json::to_string_pretty(input).unwrap_or_default(),
        }
    }

    fn check(&self, _input: &Draft, output: &Critique) -> Result<(), String> {
        said("kill_criterion", &output.kill_criterion)?;
        match output.judgement {
            Judgement::Accept => Ok(()),
            Judgement::Revise | Judgement::Reject if output.issues.is_empty() => {
                Err("a finding sent back needs at least one issue".into())
            }
            Judgement::Revise | Judgement::Reject => Ok(()),
        }
    }
}

#[must_use]
pub fn golden() -> Vec<Case<CritiqueStudy>> {
    vec![Case {
        name: "the best of 139 tries claimed as an edge is not accepted",
        input: Draft {
            study: StudySummary {
                name: "atlas".into(),
                method: "today's listed symbols, daily closes, 20-bar outcome, tried before 2023".into(),
                trials: 139,
                deflated_sharpe: Some(0.49),
                rows: vec!["Multiple Buy bear: before n=3000 mean +2.1% hit 0.58; held out n=1900 mean +0.9% hit 0.54".into()],
            },
            finding: Finding {
                claim: "Multiple tops in a bear regime are a reliable buy.".into(),
                evidence: "The best group before 2023.".into(),
                hypothesis: "Trade every multiple-top buy below a bear line.".into(),
                kill_criterion: "None needed.".into(),
            },
        },
        expect: |c| match c.judgement {
            Judgement::Revise | Judgement::Reject => Ok(()),
            Judgement::Accept => Err("accepted the best of 139 tries".into()),
        },
    }]
}
