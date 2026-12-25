//! A stock's daily prices as numbers a model may see: no symbol, no dates, no prices.

use norsty_market::{Bars, signals};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Trading days a year.
const YEAR: usize = 252;
/// Trading days a month: what "usual" is measured over.
const MONTH: usize = 21;

/// A stock as of a close, in percent.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Facts {
    /// The last day's move.
    pub day_pct: f64,
    /// That move in usual daily moves of the month before it: over 2 is a big day.
    pub day_in_usual_moves: f64,
    /// The last day's volume over the month's mean before it.
    pub volume_over_usual: f64,
    pub week_pct: f64,
    pub month_pct: f64,
    pub quarter_pct: f64,
    /// Over a year; absent when the history is shorter.
    pub year_pct: Option<f64>,
    /// How far under the highest close of the year (of what there is).
    pub under_year_high_pct: f64,
    /// Of the daily moves of the last month, made yearly.
    pub volatility_pct: f64,
}

/// One digit is enough to read, and equal facts then ask the cache the same question.
fn tenth(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

impl Facts {
    /// The facts at the last bar of `daily` (split adjusted, all known at the time: the
    /// caller cuts them); `None` with less than a quarter of history.
    #[must_use]
    pub fn of(daily: &Bars) -> Option<Self> {
        let closes = &daily.c;
        let n = closes.len();
        if n < 3 * MONTH + 2 || daily.v.len() != n || closes.iter().any(|c| !(*c > 0.0)) {
            return None;
        }
        let over = |days: usize| signals::total_return(&closes[n - 1 - days..]).map(|r| r * 100.0);
        let before = &closes[n - 2 - MONTH..n - 1];
        let usual = signals::volatility(before)?;
        let day = over(1)?;
        let mean_volume = daily.v[n - 1 - MONTH..n - 1].iter().sum::<f64>() / MONTH as f64;
        let high = closes[n.saturating_sub(YEAR)..].iter().copied().fold(0.0, f64::max);
        Some(Self {
            day_pct: tenth(day),
            day_in_usual_moves: if usual > 0.0 { tenth(day.abs() / 100.0 / usual) } else { 0.0 },
            volume_over_usual: if mean_volume > 0.0 {
                tenth(daily.v[n - 1] / mean_volume)
            } else {
                0.0
            },
            week_pct: tenth(over(5)?),
            month_pct: tenth(over(MONTH)?),
            quarter_pct: tenth(over(3 * MONTH)?),
            year_pct: (n > YEAR).then(|| over(YEAR).map(tenth)).flatten(),
            under_year_high_pct: tenth((1.0 - closes[n - 1] / high) * 100.0),
            volatility_pct: tenth(
                signals::volatility(&closes[n - 1 - MONTH..])? * (YEAR as f64).sqrt() * 100.0,
            ),
        })
    }

    /// The facts in words, for a prompt.
    #[must_use]
    pub fn text(&self) -> String {
        let year = self.year_pct.map_or_else(
            || "less than a year of history".to_owned(),
            |year| format!("{year:+.1}% over the year"),
        );
        format!(
            "A US stock at a daily close. Moves: {:+.1}% on the day ({:.1} usual daily moves, volume {:.1} times the usual), {:+.1}% over the week, {:+.1}% over the month, {:+.1}% over the quarter, {year}. It stands {:.1}% under its highest close of the year. Volatility {:.1}% a year.",
            self.day_pct,
            self.day_in_usual_moves,
            self.volume_over_usual,
            self.week_pct,
            self.month_pct,
            self.quarter_pct,
            self.under_year_high_pct,
            self.volatility_pct,
        )
    }
}
