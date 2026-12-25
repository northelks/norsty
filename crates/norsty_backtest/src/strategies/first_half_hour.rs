//! Intraday momentum (after Gao, Han, Li and Zhou, 2018, who found it in the S&P 500 fund):
//! the first half hour, counted from the close before, tends to go on. Each day hold the
//! stocks that rose most by then and sell them before the session ends, so nothing is held
//! overnight.

use norsty_market::bars::Tf;
use norsty_proto::strategies::Choice;

use super::{Param, Settings};
use crate::market::View;
use crate::portfolio::Strategy;
use crate::weights;

pub const PARAMS: [Param; 2] = [
    Param::new("after", 30, (30, 180, 30), "Minutes after the open at which it chooses"),
    Param::new("top", 10, (1, 50, 1), "How many stocks to hold"),
];

#[derive(Debug, Clone)]
pub struct FirstHalfHour {
    pub timeframe: Tf,
    /// Minutes after the open at which it chooses.
    pub after: i64,
    /// How many stocks to hold.
    pub top: usize,
    held: Vec<String>,
}

impl FirstHalfHour {
    #[must_use]
    pub fn new(timeframe: Tf, settings: &Settings) -> Self {
        Self {
            timeframe,
            after: settings.get("after") as i64,
            top: settings.get("top"),
            held: Vec::new(),
        }
    }

    /// Everything out. A stock that did not trade in this bar is sold by not being named.
    fn sell(&mut self, now: &View<'_>) -> Option<Vec<Choice>> {
        let held = std::mem::take(&mut self.held);
        let named = now.members().map(|stock| now.symbol(stock).to_owned());
        let out = |symbol| Choice {
            symbol,
            score: None,
            weight: 0.0,
            why: "the session is about to end".to_owned(),
        };
        (!held.is_empty()).then(|| named.filter(|s| held.contains(s)).map(out).collect())
    }
}

/// How far the stock has come since the close before.
fn risen(now: &View<'_>, stock: usize) -> Option<f64> {
    let before = now.days_before(stock, 1)?.pop()?;
    Some(now.bar(stock)?.close / before.close - 1.0)
}

impl Strategy for FirstHalfHour {
    fn name(&self) -> &'static str {
        "first_half_hour"
    }

    fn settings(&self) -> String {
        format!("timeframe={} after={} top={}", self.timeframe.name(), self.after, self.top)
    }

    fn timeframe(&self) -> Tf {
        self.timeframe
    }

    fn decide(&mut self, now: &View<'_>) -> Option<Vec<Choice>> {
        let (behind, ahead) = now.session();
        let bar = self.timeframe.minutes();
        // The orders fill in the next bar, so the last chance is before the last one.
        if ahead <= bar {
            return self.sell(now);
        }
        if behind < self.after || behind - bar >= self.after {
            return None;
        }
        let members: Vec<usize> = now.members().collect();
        let scores: Vec<Option<f64>> = members.iter().map(|&stock| risen(now, stock)).collect();
        let ranked = weights::top(&scores, members.len());
        let choices: Vec<Choice> = ranked
            .iter()
            .enumerate()
            .map(|(place, &i)| {
                let score = scores[i].unwrap_or_default();
                let of = format!("place {} of {}", place + 1, ranked.len());
                let (weight, why) = if place >= self.top {
                    (0.0, format!("{of}, below the top {}", self.top))
                } else if score <= 0.0 {
                    (0.0, format!("{of}, but it fell"))
                } else {
                    (1.0 / self.top as f64, of)
                };
                let symbol = now.symbol(members[i]).to_owned();
                Choice { symbol, score: Some(score), weight, why }
            })
            .collect();
        let taken = choices.iter().filter(|c| c.weight > 0.0);
        self.held = taken.map(|c| c.symbol.clone()).collect();
        Some(choices)
    }
}
