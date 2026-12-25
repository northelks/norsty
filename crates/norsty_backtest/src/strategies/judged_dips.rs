//! Dips bought on a second opinion. Once a month the code finds the stocks that fell over the
//! last ten days inside a rising year; the function agent `pick_dips` reads them as a table of
//! figures under letters and says which to buy and why. What it may answer is narrow: letters
//! from the table, each once, no more than asked for.

use std::sync::Arc;

use norsty_market::bars::Tf;
use norsty_market::signals::{total_return, volatility};
use norsty_proto::functions::{Dip, Dips};
use norsty_proto::strategies::Choice;

use super::{Param, Settings};
use crate::asked::Functions;
use crate::market::View;
use crate::portfolio::Strategy;
use crate::weights;

pub const PARAMS: [Param; 2] = [
    Param::new("shown", 12, (4, 20, 1), "How many dips the function reads"),
    Param::new("top", 5, (1, 10, 1), "How many it may pick"),
];

/// The days the rise before the dip is measured over.
const YEAR: usize = 252;
/// The days of the average a dip stays above.
const AVERAGE: usize = 200;
/// The days a dip is measured over.
const FALL: usize = 10;

#[derive(Debug)]
pub struct JudgedDips {
    pub timeframe: Tf,
    pub shown: usize,
    pub top: usize,
    functions: Arc<dyn Functions>,
}

impl JudgedDips {
    #[must_use]
    pub fn new(timeframe: Tf, settings: &Settings, functions: Arc<dyn Functions>) -> Self {
        Self { timeframe, shown: settings.get("shown"), top: settings.get("top"), functions }
    }
}

fn percent(share: f64) -> i32 {
    (share * 100.0).round() as i32
}

/// The figures of a stock that fell inside a rising year; `None` for any other.
fn dip(today: &View<'_>, stock: usize) -> Option<(f64, Dip)> {
    let closes = today.day_closes(stock, YEAR + 1)?;
    let fall = total_return(&closes[YEAR - FALL..])?;
    let year = total_return(&closes)?;
    let average = closes[YEAR + 1 - AVERAGE..].iter().sum::<f64>() / AVERAGE as f64;
    let above = closes[YEAR] / average - 1.0;
    if fall >= 0.0 || year <= 0.0 || above <= 0.0 {
        return None;
    }
    let volumes: Vec<f64> = today.days_before(stock, YEAR)?.iter().map(|b| b.volume).collect();
    let mean = |days: &[f64]| days.iter().sum::<f64>() / days.len() as f64;
    let usual = mean(&volumes);
    let busy = if usual > 0.0 { mean(&volumes[YEAR - FALL..]) / usual } else { 1.0 };
    let figures = Dip {
        id: String::new(),
        fall_pct: percent(fall),
        year_return_pct: percent(year),
        above_average_pct: percent(above),
        volatility_pct: percent(volatility(&closes)? * (YEAR as f64).sqrt()),
        volume_of_usual_pct: percent(busy),
    };
    Some((fall, figures))
}

/// A, B, C: what the function knows a stock by.
fn letter(place: usize) -> String {
    char::from(b'A' + (place % 26) as u8).to_string()
}

impl Strategy for JudgedDips {
    fn name(&self) -> &'static str {
        "judged_dips"
    }

    fn settings(&self) -> String {
        super::on(self.timeframe, format!("shown={} top={}", self.shown, self.top))
    }

    fn timeframe(&self) -> Tf {
        self.timeframe
    }

    fn decide(&mut self, today: &View<'_>) -> Option<Vec<Choice>> {
        if !super::new_month(today) {
            return None;
        }
        let members: Vec<usize> = today.members().collect();
        if members.iter().all(|&stock| today.day_closes(stock, YEAR + 1).is_none()) {
            return None;
        }
        let found: Vec<(usize, f64, Dip)> = members
            .iter()
            .filter_map(|&stock| dip(today, stock).map(|(fall, figures)| (stock, fall, figures)))
            .collect();
        // The deepest falls first.
        let falls: Vec<Option<f64>> = found.iter().map(|(_, fall, _)| Some(-fall)).collect();
        let shown = weights::top(&falls, self.shown);
        let candidates: Vec<Dip> = shown
            .iter()
            .enumerate()
            .map(|(place, &i)| Dip { id: letter(place), ..found[i].2.clone() })
            .collect();
        if candidates.is_empty() {
            return Some(Vec::new());
        }
        let picks = self.functions.pick_dips(&Dips { most: self.top, candidates })?.picks;
        Some(
            shown
                .iter()
                .enumerate()
                .map(|(place, &i)| {
                    let (stock, fall, _) = &found[i];
                    let picked = picks.iter().find(|pick| pick.id == letter(place));
                    Choice {
                        symbol: today.symbol(*stock).to_owned(),
                        score: Some(*fall),
                        weight: if picked.is_some() { 1.0 / self.top as f64 } else { 0.0 },
                        why: picked.map_or_else(
                            || "pick_dips left it".to_owned(),
                            |pick| format!("pick_dips: {}", pick.why),
                        ),
                    }
                })
                .collect(),
        )
    }
}
