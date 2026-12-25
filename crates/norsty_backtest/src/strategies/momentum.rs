//! Cross-sectional momentum (Jegadeesh and Titman, 1993): once a month hold the stocks that
//! rose most over the past year, the last month left out. A stock that fell is not bought,
//! however strong beside the others: its part stays in cash.

use norsty_market::bars::Tf;
use norsty_market::signals;
use norsty_proto::strategies::Choice;

use super::{Param, Settings};
use crate::market::View;
use crate::portfolio::Strategy;
use crate::weights;

pub const PARAMS: [Param; 3] = [
    Param::new("lookback", 231, (21, 504, 21), "Trading days the return is measured over"),
    Param::new("skip", 21, (0, 63, 7), "The newest days left out of it"),
    Param::new("top", 10, (1, 50, 1), "How many stocks to hold"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Momentum {
    pub timeframe: Tf,
    /// Trading days the return is measured over.
    pub lookback: usize,
    /// The newest days left out of it.
    pub skip: usize,
    /// How many stocks to hold.
    pub top: usize,
}

impl Momentum {
    #[must_use]
    pub fn new(timeframe: Tf, settings: &Settings) -> Self {
        Self {
            timeframe,
            lookback: settings.get("lookback"),
            skip: settings.get("skip"),
            top: settings.get("top"),
        }
    }
}

impl Strategy for Momentum {
    fn name(&self) -> &'static str {
        "momentum"
    }

    fn settings(&self) -> String {
        super::on(
            self.timeframe,
            format!("lookback={} skip={} top={}", self.lookback, self.skip, self.top),
        )
    }

    fn timeframe(&self) -> Tf {
        self.timeframe
    }

    fn decide(&mut self, today: &View<'_>) -> Option<Vec<Choice>> {
        if self.top == 0 || !super::new_month(today) {
            return None;
        }
        let members: Vec<usize> = today.members().collect();
        let scores: Vec<Option<f64>> = members
            .iter()
            .map(|&stock| {
                let closes = today.day_closes(stock, self.lookback + self.skip + 1)?;
                signals::momentum(&closes, self.lookback, self.skip)
            })
            .collect();
        // Without a year of prices for anyone there is nothing to choose from yet.
        if scores.iter().all(Option::is_none) {
            return None;
        }
        let ranked = weights::top(&scores, members.len());
        let mut choices: Vec<Choice> = ranked
            .iter()
            .enumerate()
            .map(|(place, &i)| {
                let score = scores[i].unwrap_or_default();
                let (weight, why) = if place >= self.top {
                    (
                        0.0,
                        format!(
                            "place {} of {}, below the top {}",
                            place + 1,
                            ranked.len(),
                            self.top
                        ),
                    )
                } else if score <= 0.0 {
                    (0.0, format!("place {}, but it fell", place + 1))
                } else {
                    (1.0 / self.top as f64, format!("place {} of {}", place + 1, ranked.len()))
                };
                Choice {
                    symbol: today.symbol(members[i]).to_owned(),
                    score: Some(score),
                    weight,
                    why,
                }
            })
            .collect();
        choices.extend(members.iter().zip(&scores).filter(|(_, s)| s.is_none()).map(
            |(&stock, _)| Choice {
                symbol: today.symbol(stock).to_owned(),
                score: None,
                weight: 0.0,
                why: "too short a history".to_owned(),
            },
        ));
        Some(choices)
    }
}
