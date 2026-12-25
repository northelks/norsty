//! `read_market`: how much of the capital belongs in stocks, from five figures of a group.
//! The strategy `steady_momentum` asks it once a month. It knows no date and no name, so it
//! can judge the figures and cannot remember the year.

use norsty_proto::functions::{Breadth, Posture, Stance};

use super::{SMALL, said};
use crate::lfn::golden::Case;
use crate::lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};

#[derive(Debug, Clone, Copy, Default)]
pub struct ReadMarket;

impl Lfn for ReadMarket {
    type Input = Breadth;
    type Output = Posture;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "read_market",
            version: 1,
            class: ModelClass::Fast,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: SMALL,
            retries: 2,
        }
    }

    fn prompt(&self, input: &Breadth) -> Prompt {
        Prompt {
            system: "You decide how much of a long-only stock portfolio belongs in stocks for the next month, from five figures of its group of stocks. Answer full when most stocks stand above their average and the quarter is not falling, cash when few do, the group is far under its high and volatility is well above usual, half when the figures disagree. A fall that has already turned is not a reason for cash. In one sentence of at most 25 words name the figures that decided. Never guess the date or the event behind them.".into(),
            user: serde_json::to_string_pretty(input).unwrap_or_default(),
        }
    }

    fn check(&self, input: &Breadth, output: &Posture) -> Result<(), String> {
        said("why", &output.why)?;
        if output.stance == Stance::Cash && input.above_average_pct >= 70 {
            return Err("cash while 70% or more of the stocks stand above their average".into());
        }
        Ok(())
    }
}

#[must_use]
pub fn golden() -> Vec<Case<ReadMarket>> {
    vec![
        Case {
            name: "a broad calm rise is held in full",
            input: Breadth {
                above_average_pct: 82,
                month_return_pct: 3,
                quarter_return_pct: 9,
                volatility_of_usual_pct: 85,
                under_high_pct: -1,
            },
            expect: |p| match p.stance {
                Stance::Full => Ok(()),
                Stance::Half | Stance::Cash => Err(format!("{:?}: {}", p.stance, p.why)),
            },
        },
        Case {
            name: "a broad fall in a restless market is not held in full",
            input: Breadth {
                above_average_pct: 9,
                month_return_pct: -17,
                quarter_return_pct: -22,
                volatility_of_usual_pct: 260,
                under_high_pct: -29,
            },
            expect: |p| match p.stance {
                Stance::Half | Stance::Cash => Ok(()),
                Stance::Full => Err(format!("full: {}", p.why)),
            },
        },
    ]
}
