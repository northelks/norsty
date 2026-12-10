//! Stops and low-risk entries (book ch. 6).
//!
//! - The initial stop sits where the signal stops being true: on a 3-box chart the first
//!   opposite double signal, often a row or two further after looking left, or a box past
//!   the whole pattern; on a 1-box chart a box past a shallow pattern, or a box past the
//!   pivot row of a deep one. [`crate::counts::Count::stops`] carries those two levels for
//!   each count; [`signal_stop`] gives the first opposite signal for any column.
//! - A protective trailing stop follows the highest X (lowest O) by a percentage or by a
//!   multiple of the average true range, rises only with a new high, and is breached either
//!   by any box past it or, to avoid whipsaws, only when the centre of a column is past it.
//! - A column-change stop uses a second chart whose reversal equals the stop.
//! - A low-risk entry is taken on the far side of a pattern, in the direction of the trend,
//!   with the stop a box past the pattern's extreme.
//!
//! Every level here carries the bar that made it known.

use serde::{Deserialize, Serialize};

use crate::construction::{Chart, Kind};
use crate::patterns::Side;
use crate::trendlines::{Line, Trend, main_at};

/// The box where the first opposite double signal would come for a position opened in
/// column `k`: a box past the latest column of the other kind before `k`.
#[must_use]
pub fn signal_stop(chart: &Chart, k: usize, side: Side) -> Option<i64> {
    let against = match side {
        Side::Buy => Kind::O,
        Side::Sell => Kind::X,
    };
    chart.columns[..k].iter().rev().find(|c| c.kind == against).map(|c| match side {
        Side::Buy => c.lo - 1,
        Side::Sell => c.hi + 1,
    })
}

/// How far a trailing stop stays behind the extreme.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Trail {
    /// A percentage of the extreme's price.
    Percent(f64),
    /// A price distance; for an ATR stop, the multiple times the ATR at the column's bar.
    Distance(f64),
}

/// What counts as a breach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Breach {
    /// Any box past the stop.
    AnyBox,
    /// The centre of a column past the stop (fewer whipsaws).
    ColumnCentre,
}

/// One step of a trailing stop: from column `column` on, the stop is at `price`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrailStep {
    pub column: usize,
    pub price: f64,
    /// The bar of the extreme box that moved the stop.
    pub bar: usize,
}

/// A trailing stop over a chart from column `from` on, for a position on `side`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trailing {
    pub side: Side,
    pub steps: Vec<TrailStep>,
    /// The column and bar at which the stop was breached, if it was.
    pub breached: Option<(usize, usize)>,
}

/// Follows a trailing stop from column `from`. `distance_at(bar)` gives the price distance
/// for [`Trail::Distance`] at a bar (a fixed number, or a multiple of the ATR up to that
/// bar); it is not called for [`Trail::Percent`].
#[must_use]
pub fn trailing(
    chart: &Chart,
    from: usize,
    side: Side,
    trail: Trail,
    breach: Breach,
    distance_at: &dyn Fn(usize) -> f64,
) -> Trailing {
    let price = |l: i64| chart.scale.price(l);
    let behind = |extreme: f64, bar: usize| -> f64 {
        let gap = match trail {
            Trail::Percent(p) => extreme * p / 100.0,
            Trail::Distance(m) => m * distance_at(bar),
        };
        match side {
            Side::Buy => extreme - gap,
            Side::Sell => extreme + gap,
        }
    };
    let mut out = Trailing { side, steps: Vec::new(), breached: None };
    let mut extreme: Option<i64> = None;
    let with = match side {
        Side::Buy => Kind::X,
        Side::Sell => Kind::O,
    };
    for k in from..chart.columns.len() {
        let col = chart.columns[k];
        // A breach first: a column against the position, box by box in the order they were
        // filled, measured against the stop so far.
        if col.kind != with
            && let Some(step) = out.steps.last()
        {
            let stop = step.price;
            let (start, order): (i64, Vec<i64>) = match side {
                Side::Buy => (col.hi, (col.lo..=col.hi).rev().collect()),
                Side::Sell => (col.lo, (col.lo..=col.hi).collect()),
            };
            let past = order.into_iter().find(|&l| {
                let reach = match breach {
                    Breach::AnyBox => price(l),
                    Breach::ColumnCentre => (price(l) + price(start)) / 2.0,
                };
                match side {
                    Side::Buy => reach <= stop,
                    Side::Sell => reach >= stop,
                }
            });
            if let Some(level) = past {
                out.breached = Some((k, chart.fill_bar(k, level)));
                return out;
            }
        }
        if col.kind == with {
            // Box by box in the order they were filled: each new extreme may move the stop,
            // so a reader at any bar sees the stop as it stood then.
            let boxes: Vec<i64> = match side {
                Side::Buy => (col.lo..=col.hi).filter(|&l| extreme.is_none_or(|e| l > e)).collect(),
                Side::Sell => {
                    (col.lo..=col.hi).rev().filter(|&l| extreme.is_none_or(|e| l < e)).collect()
                }
            };
            for level in boxes {
                extreme = Some(level);
                let bar = chart.fill_bar(k, level);
                let candidate = behind(price(level), bar);
                // The stop only moves the position's way.
                let moves = out.steps.last().is_none_or(|s| match side {
                    Side::Buy => candidate > s.price,
                    Side::Sell => candidate < s.price,
                });
                if moves {
                    out.steps.push(TrailStep { column: k, price: candidate, bar });
                }
            }
        }
    }
    out
}

/// The reversal that turns a `box_pct` log chart into a column-change stop of `stop_pct`:
/// the first column of the other kind is the exit.
#[must_use]
pub fn column_change_reversal(stop_pct: f64, box_pct: f64) -> i64 {
    // Boxes compound, so the reversal is the number of boxes whose product reaches the stop.
    let boxes = (1.0 - stop_pct / 100.0).ln() / (1.0 + box_pct / 100.0).ln();
    (boxes.abs() - 1e-9).ceil().max(1.0) as i64
}

/// A low-risk entry: the column of the trend's kind that starts off a base holding at or
/// beyond the previous one, inside a standing main trend line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LowRisk {
    pub side: Side,
    pub column: usize,
    /// The box that turned the column (the reversal box): the entry.
    pub entry: i64,
    /// A box past the lower of the two bases.
    pub stop: i64,
    pub bar: usize,
}

/// Low-risk entries on charts with a reversal of two or more, with the trend of the main
/// line standing at the entry's bar.
#[must_use]
pub fn low_risk_entries(chart: &Chart, mains: &[Line]) -> Vec<LowRisk> {
    let cols = &chart.columns;
    let rev = chart.reversal;
    let mut out = Vec::new();
    if rev < 2 {
        return out;
    }
    for k in 3..cols.len() {
        let (col, base, earlier) = (cols[k], cols[k - 1], cols[k - 3]);
        let (side, holds, entry, stop) = match col.kind {
            Kind::X => {
                (Side::Buy, base.lo >= earlier.lo, col.lo + rev - 1, earlier.lo.min(base.lo) - 1)
            }
            Kind::O => {
                (Side::Sell, base.hi <= earlier.hi, col.hi - rev + 1, earlier.hi.max(base.hi) + 1)
            }
        };
        if !holds || !(col.lo..=col.hi).contains(&entry) {
            continue;
        }
        let bar = chart.fill_bar(k, entry);
        let with_trend = main_at(mains, bar).is_some_and(|l| {
            matches!((l.trend, side), (Trend::Bull, Side::Buy) | (Trend::Bear, Side::Sell))
        });
        if with_trend {
            out.push(LowRisk { side, column: k, entry, stop, bar });
        }
    }
    out
}
