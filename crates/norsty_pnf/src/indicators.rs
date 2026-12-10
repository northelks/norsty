//! P&F charts of indicators (book ch. 7).
//!
//! P&F needs reversals, so smoothed lines (moving averages, MACD) make poor charts. Good
//! subjects are relative strength (one price over another), cumulative lines such as
//! on-balance volume, and unsmoothed oscillators such as RSI and momentum. They are read like
//! price charts: trend lines first, then signals; counts give a level to watch, not a value.
//!
//! - Relative strength is normalised to 100 at a base bar so charts of a universe start
//!   together and compare directly; it takes the same percentage box as the price chart.
//! - OBV has no meaningful percentage changes, so its box is about 1% of its range so far.
//! - An oscillator on a fixed 0-100 scale takes a fixed box such as 1 point with 3 reversal.
//!
//! [`chart`] builds any such line with the bar numbers of the price series it came from.

use crate::construction::{BuildError, Chart, Method, ScaleKind, Series, build};

/// `a / b`, divided by its value at bar `base` and times 100: 113 means the numerator has
/// done 13% better than the benchmark since `base`. The line at bar `t` is known only when
/// `base <= t`; the default base is the first bar.
#[must_use]
pub fn relative_strength(a: &[f64], b: &[f64], base: usize) -> Vec<f64> {
    let ratio: Vec<f64> =
        a.iter().zip(b).map(|(x, y)| if *y != 0.0 { x / y } else { f64::NAN }).collect();
    let at = ratio.get(base).copied().filter(|r| r.is_finite() && *r != 0.0);
    match at {
        Some(r) => ratio.iter().map(|x| x / r * 100.0).collect(),
        None => vec![f64::NAN; ratio.len()],
    }
}

/// On-balance volume: volume added on an up close, taken away on a down close.
#[must_use]
pub fn obv(close: &[f64], volume: &[f64]) -> Vec<f64> {
    let mut total = 0.0;
    close
        .iter()
        .zip(volume)
        .enumerate()
        .map(|(i, (c, v))| {
            if i > 0 {
                let prev = close[i - 1];
                if *c > prev {
                    total += v;
                } else if *c < prev {
                    total -= v;
                }
            }
            total
        })
        .collect()
}

/// A box of `pct` percent of the range of `values` up to and including bar `bar`.
#[must_use]
pub fn range_box(values: &[f64], bar: usize, pct: f64) -> Option<f64> {
    let known = values.get(..=bar.min(values.len().saturating_sub(1)))?;
    let finite = known.iter().copied().filter(|v| v.is_finite());
    let (lo, hi) =
        finite.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let size = (hi - lo) * pct / 100.0;
    (size > 0.0 && size.is_finite()).then_some(size)
}

/// Momentum: the percentage change over `n` bars.
#[must_use]
pub fn momentum(close: &[f64], n: usize) -> Vec<f64> {
    (0..close.len())
        .map(|i| match i.checked_sub(n).map(|j| close[j]) {
            Some(prev) if n > 0 && prev != 0.0 => (close[i] / prev - 1.0) * 100.0,
            Some(_) | None => f64::NAN,
        })
        .collect()
}

/// A close-only chart of an indicator line. Leading values that are not finite (an
/// indicator's warm-up) are skipped and later gaps carry the last value forward; the chart's
/// bars are the line's own positions, so they match the price series it came from.
pub fn chart(
    values: &[f64],
    box_size: f64,
    reversal: i64,
    scale: ScaleKind,
) -> Result<Option<Chart>, BuildError> {
    let Some(first) = values.iter().position(|v| v.is_finite()) else { return Ok(None) };
    let mut last = values[first];
    let line: Vec<f64> = values[first..]
        .iter()
        .map(|v| {
            if v.is_finite() {
                last = *v;
            }
            last
        })
        .collect();
    let series = Series { close: &line, high: None, low: None, open: None };
    let mut chart = build(series, box_size, reversal, Method::Close, scale)?;
    for column in &mut chart.columns {
        column.i0 += first;
        column.i1 += first;
    }
    for fills in &mut chart.fills {
        for bar in fills.iter_mut() {
            *bar += first;
        }
    }
    Ok(Some(chart))
}
