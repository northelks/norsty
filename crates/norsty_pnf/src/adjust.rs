//! Splits and dividends: an explicit choice of prices for a chart.
//!
//! A split moves every past price, so it moves every box level of a chart built before it:
//! on a fixed box the history shrinks by the ratio, on a percentage box it shifts by
//! `ln(ratio) / ln(1 + box)` levels, rarely a whole number, so box edges fall elsewhere and
//! the columns themselves can change. Raw prices are worse: a 2-for-1 split reads as a
//! halving and draws a column of Os with sell signals that never happened.
//!
//! The choice made here:
//!
//! - Charts use split-adjusted prices, adjusted only for the splits known at the bar being
//!   read. A chartist at bar `t` had history adjusted for the splits up to `t` and redrew it
//!   when a new split came; [`as_known_at`] gives those prices, and [`segments`] the bar
//!   ranges between splits over which one adjusted series holds, so a backtest rebuilds the
//!   chart once per split instead of once per bar.
//! - Dividends are not adjusted: P&F follows the traded price, and a dividend-adjusted
//!   history changes every past level a little each quarter. Returns of a strategy count
//!   dividends separately (the backtest's job).

use serde::{Deserialize, Serialize};

/// A split taking effect at bar `bar`: prices before it are divided by `ratio` (2.0 for a
/// 2-for-1 split, 0.1 for a 1-for-10 reverse split).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Split {
    pub bar: usize,
    pub ratio: f64,
}

/// The prices of bars `0..=t` as a reader at bar `t` saw them: each divided by the ratios of
/// the splits that took effect after its bar and by bar `t`. Later splits are not applied.
#[must_use]
pub fn as_known_at(prices: &[f64], splits: &[Split], t: usize) -> Vec<f64> {
    let end = (t + 1).min(prices.len());
    let known: Vec<&Split> = splits.iter().filter(|s| s.bar <= t && s.ratio > 0.0).collect();
    (0..end)
        .map(|i| {
            let factor: f64 = known.iter().filter(|s| s.bar > i).map(|s| s.ratio).product();
            prices[i] / factor
        })
        .collect()
}

/// The bar ranges over which one adjusted series holds: from the start, or from a split's
/// bar, up to the bar before the next split, over `bars` bars.
#[must_use]
pub fn segments(splits: &[Split], bars: usize) -> Vec<(usize, usize)> {
    let mut starts: Vec<usize> =
        splits.iter().map(|s| s.bar).filter(|&b| b > 0 && b < bars).collect();
    starts.sort_unstable();
    starts.dedup();
    let mut out = Vec::new();
    let mut from = 0;
    for start in starts {
        out.push((from, start - 1));
        from = start;
    }
    if bars > 0 {
        out.push((from, bars - 1));
    }
    out
}
