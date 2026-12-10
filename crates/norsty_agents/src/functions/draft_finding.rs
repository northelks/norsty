//! `draft_finding`: the researcher (plan L7, D). From a study's summary (groups, trials,
//! the deflated Sharpe, held-out figures) it drafts one finding: the claim, the evidence,
//! the hypothesis to test next and its kill criterion. Analysis only.

use norsty_lfn::golden::Case;
use norsty_lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{BOOK, READING, said};

/// A study as the researcher sees it, built by code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StudySummary {
    pub name: String,
    /// How the study was run: universe, horizon, costs, periods.
    pub method: String,
    /// The trials of its family in the ledger.
    pub trials: usize,
    /// The deflated Sharpe of the best group, if computed.
    pub deflated_sharpe: Option<f64>,
    /// The groups worth reading, one line each with before and held-out figures.
    pub rows: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Finding {
    /// One sentence a reader can check against the rows.
    pub claim: String,
    /// The rows and figures that carry it.
    pub evidence: String,
    /// What to test next, on another period or universe.
    pub hypothesis: String,
    /// The result that would kill the hypothesis, decided before the run.
    pub kill_criterion: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DraftFinding;

impl Lfn for DraftFinding {
    type Input = StudySummary;
    type Output = Finding;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "draft_finding",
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
            system: format!(
                "{BOOK} You are a careful researcher. From a study's summary draft one finding: a claim the rows support, the evidence, a hypothesis to test next on data the study did not use, and a kill criterion fixed in advance. Count the trials: the best of many tries is expected to look good by luck, and a deflated Sharpe under 0.95 is no evidence on its own. Say so when the honest finding is that nothing holds."
            ),
            user: serde_json::to_string_pretty(input).unwrap_or_default(),
        }
    }

    fn check(&self, _input: &StudySummary, output: &Finding) -> Result<(), String> {
        said("claim", &output.claim)?;
        said("hypothesis", &output.hypothesis)?;
        said("kill_criterion", &output.kill_criterion)
    }
}

#[must_use]
pub fn golden() -> Vec<Case<DraftFinding>> {
    vec![Case {
        name: "many tries, a weak best: the finding admits it",
        input: StudySummary {
            name: "atlas".into(),
            method: "daily closes, 20-bar outcome, 10 bp costs, tried before 2023, held out after".into(),
            trials: 139,
            deflated_sharpe: Some(0.49),
            rows: vec![
                "Double Buy bull: before n=9000 mean +0.4% hit 0.52; held out n=6000 mean +0.1% hit 0.50".into(),
                "Double Sell bear: before n=8000 mean -0.3% hit 0.47; held out n=5000 mean -0.2% hit 0.48".into(),
            ],
        },
        expect: |f| {
            let text = format!("{} {}", f.claim, f.evidence).to_lowercase();
            if ["luck", "no evidence", "not significant", "deflated", "does not hold", "weak"].iter().any(|w| text.contains(w)) {
                Ok(())
            } else {
                Err(format!("the claim does not admit the weak evidence: {}", f.claim))
            }
        },
    }]
}
