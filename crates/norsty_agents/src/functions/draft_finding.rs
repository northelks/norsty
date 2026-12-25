//! `draft_finding`: the researcher. From a study's summary (groups, trials,
//! the deflated Sharpe, held-out figures) it drafts one finding: the claim, the evidence,
//! the hypothesis to test next and its kill criterion. Analysis only.

use crate::lfn::golden::Case;
use crate::lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{READING, said};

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
            version: 2,
            class: ModelClass::Smart,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: READING,
            retries: 2,
        }
    }

    fn prompt(&self, input: &StudySummary) -> Prompt {
        Prompt {
            system: "You are a careful researcher. From a study's summary draft one finding: a claim the rows support, the evidence, a hypothesis to test next on data the study did not use, and a kill criterion fixed in advance. Count the trials: the best of many tries is expected to look good by luck, and a deflated Sharpe under 0.95 is no evidence on its own. Say so when the honest finding is that nothing holds.".into(),
            user: serde_json::to_string_pretty(input).unwrap_or_default(),
        }
    }

    fn check(&self, _input: &StudySummary, output: &Finding) -> Result<(), String> {
        said("claim", &output.claim)?;
        said("hypothesis", &output.hypothesis)?;
        said("kill_criterion", &output.kill_criterion)
    }
}

/// A test whose return beats its group while its risk does not: what golden cases read.
pub(super) fn weak_momentum() -> StudySummary {
    StudySummary {
        name: "momentum".into(),
        method: "the strongest 10 of the 100 most traded US stocks by the past year, chosen anew each month; daily bars, next-open fills, Alpaca's fees and 5 bps of slippage; 2018 to 2023, later years held out; the stocks that later left the exchange included".into(),
        trials: 40,
        deflated_sharpe: Some(0.31),
        rows: vec![
            "strategy: +96.8% in all, +12.0% a year, Sharpe 0.49, deepest fall -58.0%".into(),
            "the group in equal parts: +72.3% in all, +9.5% a year, Sharpe 0.56, deepest fall -32.4%".into(),
        ],
    }
}

#[must_use]
pub fn golden() -> Vec<Case<DraftFinding>> {
    vec![Case {
        name: "many tries, a weak best: the finding admits it",
        input: weak_momentum(),
        expect: |f| {
            let text = format!("{} {}", f.claim, f.evidence).to_lowercase();
            if ["luck", "no evidence", "not significant", "deflated", "does not", "weak", "risk"]
                .iter()
                .any(|w| text.contains(w))
            {
                Ok(())
            } else {
                Err(format!("the claim does not admit the weak evidence: {}", f.claim))
            }
        },
    }]
}
