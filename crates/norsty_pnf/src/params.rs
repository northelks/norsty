//! Choosing chart parameters (book ch. 6).
//!
//! The reversal sets the method of analysis (1-box charts look inside 3-box charts, 2-box
//! sits between) and does not change the time horizon; the box size does. A universe is
//! kept consistent with one percentage box on log charts. A box can come from a share of
//! the price rounded to a readable step, or from volatility (a multiple of the average true
//! range over a chosen period). Gaps, boxes no bar traded through, show volatility: many of
//! them mean the box is too small for the data's time frame.

use serde::{Deserialize, Serialize};

use crate::construction::{Chart, Series};
use crate::ta::{atr_box, nice_box_below};

/// A box of about `pct` percent of `price`, rounded down to 1, 2, 2.5 or 5 times a power of
/// ten.
#[must_use]
pub fn pct_box(price: f64, pct: f64) -> Option<f64> {
    let v = price * pct / 100.0;
    (v > 0.0 && v.is_finite()).then(|| nice_box_below(v))
}

/// A box from the average true range of the `period` bars up to and including `bar`, times
/// `factor`: only bars known at `bar` decide it.
#[must_use]
pub fn volatility_box(series: Series<'_>, bar: usize, period: usize, factor: f64) -> Option<f64> {
    let end = (bar + 1).min(series.close.len());
    let close = &series.close[..end];
    let high = series.high.map_or(close, |h| &h[..end]);
    let low = series.low.map_or(close, |l| &l[..end]);
    atr_box(high, low, close, period, factor)
}

/// The gaps of one column: boxes no bar of the column traded through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnGaps {
    pub column: usize,
    pub levels: Vec<i64>,
    /// At least this many bars built the column: one per traded box.
    pub min_bars: usize,
}

/// The gaps of every column: a box is a gap when no bar from the column's first to its last
/// traded inside the box (from its level up to the next) (the close alone when the series has no highs and
/// lows).
#[must_use]
pub fn gaps(chart: &Chart, series: Series<'_>) -> Vec<ColumnGaps> {
    let high = series.high.unwrap_or(series.close);
    let low = series.low.unwrap_or(series.close);
    chart
        .columns
        .iter()
        .enumerate()
        .map(|(k, col)| {
            let last = series.close.len().saturating_sub(1);
            let span = col.i0.min(last)..=col.i1.min(last);
            let traded = |level: i64| {
                // A box covers the prices from its level up to the next one.
                let (from, to) = (chart.scale.price(level), chart.scale.price(level + 1));
                span.clone().any(|i| low[i] < to - 1e-12 && high[i] >= from - 1e-9)
            };
            let levels: Vec<i64> = (col.lo..=col.hi).filter(|&l| !traded(l)).collect();
            let min_bars = (col.size() as usize).saturating_sub(levels.len());
            ColumnGaps { column: k, levels, min_bars }
        })
        .collect()
}
