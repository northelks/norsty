//! `pick_dips`: which of the stocks that fell inside a rising year are worth buying. The
//! strategy `judged_dips` asks it once a month. The stocks come as letters with figures, and
//! [`check`](crate::lfn::Lfn::check) refuses a letter that was not shown, a letter named
//! twice and more picks than asked for.

use std::collections::BTreeSet;

use norsty_proto::functions::{Dip, Dips, Picks};

use super::{SMALL, said};
use crate::lfn::golden::Case;
use crate::lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};

#[derive(Debug, Clone, Copy, Default)]
pub struct PickDips;

impl Lfn for PickDips {
    type Input = Dips;
    type Output = Picks;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "pick_dips",
            version: 1,
            class: ModelClass::Fast,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: SMALL,
            retries: 2,
        }
    }

    fn prompt(&self, input: &Dips) -> Prompt {
        Prompt {
            system: "You choose which dips to buy for the next month. Each candidate is a stock under a letter that fell over the last ten days inside a rising year. Prefer a moderate fall in a steady riser: a strong year, still clearly above its average, volatility not extreme. Be wary of a deep fall on heavy volume, which often has a reason the figures do not show, and of a stock already close to its average. Pick at most the number asked for, each letter once; pick fewer, or none, when few look good. For each pick give one reason of at most 12 words from its figures. Never guess which stock it is.".into(),
            user: serde_json::to_string_pretty(input).unwrap_or_default(),
        }
    }

    fn check(&self, input: &Dips, output: &Picks) -> Result<(), String> {
        if output.picks.len() > input.most {
            return Err(format!("{} picks, at most {} wanted", output.picks.len(), input.most));
        }
        let mut seen = BTreeSet::new();
        for pick in &output.picks {
            if !input.candidates.iter().any(|dip| dip.id == pick.id) {
                return Err(format!("{} is not one of the candidates", pick.id));
            }
            if !seen.insert(&pick.id) {
                return Err(format!("{} is picked twice", pick.id));
            }
            said("why", &pick.why)?;
        }
        Ok(())
    }
}

fn shown(id: &str, [fall, year, above, volatility, volume]: [i32; 5]) -> Dip {
    Dip {
        id: id.to_owned(),
        fall_pct: fall,
        year_return_pct: year,
        above_average_pct: above,
        volatility_pct: volatility,
        volume_of_usual_pct: volume,
    }
}

#[must_use]
pub fn golden() -> Vec<Case<PickDips>> {
    vec![Case {
        name: "the steady riser is taken, the crash on heavy volume is left",
        input: Dips {
            most: 1,
            candidates: vec![
                shown("A", [-31, 4, 1, 88, 420]),
                shown("B", [-5, 34, 14, 22, 95]),
                shown("C", [-19, 6, 1, 71, 260]),
            ],
        },
        expect: |answer| match answer.picks.as_slice() {
            [pick] if pick.id == "B" => Ok(()),
            other => Err(format!("{other:?}")),
        },
    }]
}
