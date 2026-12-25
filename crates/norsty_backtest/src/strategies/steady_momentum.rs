//! Momentum that asks how much to hold. Once a month the code ranks the stocks as
//! [`Momentum`] does and measures the whole group; the function agent `read_market` reads
//! those five figures and answers full, half or cash. The model never picks a stock and never
//! learns which stocks or which month it is.

use std::sync::Arc;

use norsty_market::bars::Tf;
use norsty_market::signals::{mean_and_deviation, total_return};
use norsty_proto::functions::Breadth;
use norsty_proto::strategies::Choice;

use super::{Momentum, Param, Settings};
use crate::asked::Functions;
use crate::market::View;
use crate::portfolio::Strategy;

pub const PARAMS: [Param; 3] = [
    Param::new("lookback", 231, (21, 504, 21), "Trading days the return is measured over"),
    Param::new("skip", 21, (0, 63, 7), "The newest days left out of it"),
    Param::new("top", 10, (1, 50, 1), "How many stocks to hold"),
];

/// The days the high is looked for in.
const YEAR: usize = 252;
/// The days of the average a stock stands above or under.
const AVERAGE: usize = 200;
/// The days of the quarter's return.
const QUARTER: usize = 63;
/// The days of the month's return and of the volatility now.
const MONTH: usize = 21;

#[derive(Debug)]
pub struct SteadyMomentum {
    ranking: Momentum,
    functions: Arc<dyn Functions>,
}

impl SteadyMomentum {
    #[must_use]
    pub fn new(timeframe: Tf, settings: &Settings, functions: Arc<dyn Functions>) -> Self {
        Self { ranking: Momentum::new(timeframe, settings), functions }
    }
}

/// The middle value; `None` for none.
fn middle(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied()
}

fn percent(share: f64) -> i32 {
    (share * 100.0).round() as i32
}

/// The daily returns of a row of closes.
fn returns(closes: &[f64]) -> Vec<f64> {
    closes.windows(2).map(|pair| pair[1] / pair[0] - 1.0).collect()
}

/// The state of the group today; `None` before its stocks have a year of prices.
fn breadth(today: &View<'_>) -> Option<Breadth> {
    let years: Vec<Vec<f64>> =
        today.members().filter_map(|stock| today.day_closes(stock, YEAR + 1)).collect();
    if years.is_empty() {
        return None;
    }
    let count = years.len() as f64;
    let above = years.iter().filter(|closes| {
        let recent = &closes[closes.len() - AVERAGE..];
        closes[YEAR] > recent.iter().sum::<f64>() / AVERAGE as f64
    });
    let over = |days: usize| {
        middle(years.iter().filter_map(|closes| total_return(&closes[YEAR - days..])).collect())
    };
    let restless = |closes: &Vec<f64>| {
        let daily = returns(closes);
        let (_, usual) = mean_and_deviation(&daily)?;
        let (_, now) = mean_and_deviation(&daily[daily.len() - MONTH..])?;
        (usual > 0.0).then(|| now / usual)
    };
    // The group in equal parts, from 1 a year ago.
    let group = |day: usize| years.iter().map(|c| c[day] / c[0]).sum::<f64>() / count;
    let high = (0..=YEAR).map(group).fold(f64::MIN, f64::max);
    Some(Breadth {
        above_average_pct: percent(above.count() as f64 / count),
        month_return_pct: percent(over(MONTH)?),
        quarter_return_pct: percent(over(QUARTER)?),
        volatility_of_usual_pct: percent(middle(years.iter().filter_map(restless).collect())?),
        under_high_pct: percent(group(YEAR) / high - 1.0),
    })
}

impl Strategy for SteadyMomentum {
    fn name(&self) -> &'static str {
        "steady_momentum"
    }

    fn settings(&self) -> String {
        self.ranking.settings()
    }

    fn timeframe(&self) -> Tf {
        self.ranking.timeframe
    }

    fn decide(&mut self, today: &View<'_>) -> Option<Vec<Choice>> {
        let mut choices = self.ranking.decide(today)?;
        let posture = self.functions.read_market(&breadth(today)?)?;
        let share = posture.stance.share();
        for choice in choices.iter_mut().filter(|c| c.weight > 0.0) {
            choice.weight *= share;
            choice.why =
                format!("{} · read_market: {}, {}", choice.why, posture.stance.name(), posture.why);
        }
        Some(choices)
    }
}
