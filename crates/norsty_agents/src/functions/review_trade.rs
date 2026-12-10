//! `review_trade`: a closed trade's card judged: was the loss or the gain earned by the
//! rules or by luck, and one lesson to test on another period.

use norsty_lfn::golden::Case;
use norsty_lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{BOOK, READING, said};

/// A trade card, built by code (plan L7, the analyst).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TradeCard {
    /// `long` or `short`.
    pub side: String,
    /// The signal that opened it, such as `Triple buy`.
    pub entry_signal: String,
    /// Why it closed: `stop`, `target`, `reversal signal`, `column change`.
    pub exit_reason: String,
    /// Tokens at the entry and at the exit, oldest first.
    pub tokens_at_entry: Vec<String>,
    pub tokens_at_exit: Vec<String>,
    /// The worst and best excursion and the result, in percent.
    pub mae_pct: f64,
    pub mfe_pct: f64,
    pub return_pct: f64,
    /// Whether the vertical count's target was met.
    pub count_met: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The rules did what they should, whatever the result.
    Sound,
    /// The rules let it go wrong: a weak entry, a stop too tight or too loose.
    Flawed,
    /// The result came from luck, not the rules.
    Luck,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Review {
    pub verdict: Verdict,
    pub why: String,
    /// One change to test on another period.
    pub lesson: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ReviewTrade;

impl Lfn for ReviewTrade {
    type Input = TradeCard;
    type Output = Review;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "review_trade",
            version: 1,
            class: ModelClass::Smart,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: READING,
            retries: 2,
        }
    }

    fn prompt(&self, input: &TradeCard) -> Prompt {
        Prompt {
            system: format!(
                "{BOOK} Judge a closed trade by its card: were the rules sound, flawed, or was the result luck? Then give one concrete change to test on another period. A good result can come from flawed rules, and a loss from sound ones."
            ),
            user: serde_json::to_string_pretty(input).unwrap_or_default(),
        }
    }

    fn check(&self, _input: &TradeCard, output: &Review) -> Result<(), String> {
        said("why", &output.why)?;
        said("lesson", &output.lesson)
    }
}

#[must_use]
pub fn golden() -> Vec<Case<ReviewTrade>> {
    vec![Case {
        name: "a sell signal bought into, stopped out at once",
        input: TradeCard {
            side: "long".into(),
            entry_signal: "Double sell".into(),
            exit_reason: "stop".into(),
            tokens_at_entry: "X5. O4. X3< O5<".split(' ').map(str::to_owned).collect(),
            tokens_at_exit: "X5. O4. X3< O8<".split(' ').map(str::to_owned).collect(),
            mae_pct: -6.0,
            mfe_pct: 0.4,
            return_pct: -5.5,
            count_met: None,
        },
        expect: |r| match r.verdict {
            Verdict::Flawed => Ok(()),
            Verdict::Sound | Verdict::Luck => Err(format!("{:?}", r.verdict)),
        },
    }]
}
