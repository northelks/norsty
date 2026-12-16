//! Overlays on P&F charts (book ch. 10).
//!
//! A P&F chart's x-axis is columns, so averages run over columns, each represented by its
//! centre (the middle of its lowest and highest box). They define the trend; they do not give
//! signals: a crossover of a short average over a longer one, or a switch of the parabolic,
//! puts the chart on alert, and the next P&F signal that way is the one to take.
//!
//! - Column moving averages (simple or exponential) and Bollinger bands on column centres;
//!   the bands' width in boxes shows the squeeze (a width as narrow as earlier squeezes).
//! - The parabolic stop and reverse on column highs and lows.
//! - Activity histograms: how many marks each box level holds, and how much volume traded at
//!   each level, both up to a chosen bar (a frozen histogram to compare with later price).
//!
//! An average or band of a column is known once the column is complete (the next one has
//! started); a switch is known at the bar it happens.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::construction::{Chart, Series};
use crate::patterns::{Event, Pattern, Side};

/// The centre price of every column.
#[must_use]
pub fn centres(chart: &Chart) -> Vec<f64> {
    chart
        .columns
        .iter()
        .map(|c| (chart.scale.price(c.lo) + chart.scale.price(c.hi)) / 2.0)
        .collect()
}

/// How an average weighs the columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Average {
    Simple,
    Exponential,
}

/// A moving average of column centres over `n` columns (NaN until there are enough).
#[must_use]
pub fn column_average(chart: &Chart, n: usize, average: Average) -> Vec<f64> {
    let c = centres(chart);
    match average {
        Average::Simple => crate::ta::sma(&c, n),
        Average::Exponential => crate::ta::ema(&c, n),
    }
}

/// The bar at which column `k` is complete: when the next column starts. The last column is
/// never complete.
fn complete_at(chart: &Chart, k: usize) -> Option<usize> {
    chart.columns.get(k + 1).map(|c| c.i0)
}

/// A change of the trend switch: from this bar on, take the next signal toward `side`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switch {
    pub side: Side,
    /// The column in which the switch happened (for an average, the crossover column).
    pub column: usize,
    pub bar: usize,
}

/// Switches from crossovers of a `fast` over a `slow` column average, each known when its
/// crossover column is complete.
#[must_use]
pub fn crossovers(chart: &Chart, fast: usize, slow: usize, average: Average) -> Vec<Switch> {
    let (f, s) = (column_average(chart, fast, average), column_average(chart, slow, average));
    let mut out = Vec::new();
    let mut above: Option<bool> = None;
    for k in 0..chart.columns.len() {
        if !(f[k].is_finite() && s[k].is_finite()) {
            continue;
        }
        // Equal averages have not crossed: the state stays, so neither side wins a tie.
        let now = match f[k].partial_cmp(&s[k]) {
            Some(std::cmp::Ordering::Greater) => true,
            Some(std::cmp::Ordering::Less) => false,
            Some(std::cmp::Ordering::Equal) | None => continue,
        };
        if above.is_some_and(|a| a != now)
            && let Some(bar) = complete_at(chart, k)
        {
            out.push(Switch { side: if now { Side::Buy } else { Side::Sell }, column: k, bar });
        }
        if complete_at(chart, k).is_some() {
            above = Some(now);
        }
    }
    out
}

/// The parabolic stop and reverse on columns: Wilder's rule with column highs and lows,
/// acceleration from `step` by `step` up to `max`. Returns the switches; the first trend is
/// set by the first two columns.
#[must_use]
pub fn parabolic(chart: &Chart, step: f64, max: f64) -> Vec<Switch> {
    let cols = &chart.columns;
    let price = |l: i64| chart.scale.price(l);
    let mut out = Vec::new();
    if cols.len() < 2 {
        return out;
    }
    let mut up = cols[1].is_x();
    let (mut sar, mut extreme) = if up {
        (price(cols[0].lo), price(cols[1].hi))
    } else {
        (price(cols[0].hi), price(cols[1].lo))
    };
    let mut af = step;
    for k in 2..cols.len() {
        // The stop for column k comes from the complete columns before it.
        let next = sar + af * (extreme - sar);
        sar = if up {
            next.min(price(cols[k - 1].lo)).min(price(cols[k - 2].lo))
        } else {
            next.max(price(cols[k - 1].hi)).max(price(cols[k - 2].hi))
        };
        let col = cols[k];
        let crossed = if up { price(col.lo) < sar } else { price(col.hi) > sar };
        if crossed {
            // The first box past the stop, in the order the column filled.
            let level = if up {
                (col.lo..=col.hi).rev().find(|&l| price(l) < sar).unwrap_or(col.lo)
            } else {
                (col.lo..=col.hi).find(|&l| price(l) > sar).unwrap_or(col.hi)
            };
            up = !up;
            out.push(Switch {
                side: if up { Side::Buy } else { Side::Sell },
                column: k,
                bar: chart.fill_bar(k, level),
            });
            sar = extreme;
            extreme = if up { price(col.hi) } else { price(col.lo) };
            af = step;
            continue;
        }
        let edge = if up { price(col.hi) } else { price(col.lo) };
        if (up && edge > extreme) || (!up && edge < extreme) {
            extreme = edge;
            af = (af + step).min(max);
        }
    }
    out
}

/// The P&F signals a trend switch lets through: after each switch, the first basic signal
/// its way at or after the switch's bar and before the next switch.
#[must_use]
pub fn filtered(events: &[Event], switches: &[Switch]) -> Vec<Event> {
    let basic = |e: &&Event| {
        matches!(e.pattern, Pattern::Double | Pattern::Triple | Pattern::Multiple { .. })
    };
    let mut out = Vec::new();
    for (i, s) in switches.iter().enumerate() {
        let until = switches.get(i + 1).map_or(usize::MAX, |n| n.bar);
        if let Some(e) = events
            .iter()
            .filter(basic)
            .find(|e| e.side == s.side && e.bar >= s.bar && e.bar < until && e.column >= s.column)
        {
            out.push(*e);
        }
    }
    out
}

/// Bollinger bands of one column.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Band {
    pub middle: f64,
    pub upper: f64,
    pub lower: f64,
    /// Boxes between the bands at the middle's level.
    pub width_boxes: f64,
}

/// Bollinger bands over `n` columns with `k` standard deviations (`None` until there are
/// enough columns). The chapter finds about half the time-chart length, 13 columns, better.
#[must_use]
pub fn bollinger(chart: &Chart, n: usize, k: f64) -> Vec<Option<Band>> {
    let c = centres(chart);
    let (middle, upper, lower) = crate::ta::bollinger(&c, n, k);
    (0..c.len())
        .map(|i| {
            let (m, u, l) = (middle[i], upper[i], lower[i]);
            (m.is_finite() && u.is_finite() && l.is_finite()).then(|| Band {
                middle: m,
                upper: u,
                lower: l,
                width_boxes: chart.scale.level(u) - chart.scale.level(l),
            })
        })
        .collect()
}

/// Columns whose band is as narrow as or narrower than every complete band before it: the
/// squeeze, measured in boxes since the chart has no time.
#[must_use]
pub fn squeezes(bands: &[Option<Band>]) -> Vec<usize> {
    let mut narrowest = f64::INFINITY;
    let mut out = Vec::new();
    for (k, band) in bands.iter().enumerate() {
        if let Some(b) = band {
            if b.width_boxes <= narrowest {
                if narrowest.is_finite() {
                    out.push(k);
                }
                narrowest = b.width_boxes;
            }
        }
    }
    out
}

/// Marks at each box level filled by bar `upto`: the Price Level Activity histogram.
#[must_use]
pub fn price_activity(chart: &Chart, upto: usize) -> BTreeMap<i64, usize> {
    let mut out = BTreeMap::new();
    for (k, col) in chart.columns.iter().enumerate() {
        for (level, kind) in col.marks() {
            // A one-step-back mark of the other kind was filled at the column's first bar.
            let bar = if kind == col.kind { chart.fill_bar(k, level) } else { col.i0 };
            if bar <= upto {
                *out.entry(level).or_insert(0) += 1;
            }
        }
    }
    out
}

/// Volume at each box level, from the close of every bar up to `upto`: the Volume at Price
/// Level histogram.
#[must_use]
pub fn volume_at_price(
    chart: &Chart,
    series: Series<'_>,
    volume: &[f64],
    upto: usize,
) -> BTreeMap<i64, f64> {
    let mut out = BTreeMap::new();
    let end = (upto + 1).min(series.close.len()).min(volume.len());
    for i in 0..end {
        let level = chart.scale.floor(series.close[i]);
        *out.entry(level).or_insert(0.0) += volume[i];
    }
    out
}

/// The Price Level Activity histogram counting only boxes where the price traded (ch. 10, the
/// effect of gaps): a box a gap skipped holds no activity. Clearer edges of the busy areas
/// than [`price_activity`] on charts with small boxes.
#[must_use]
pub fn price_activity_traded(
    chart: &Chart,
    series: Series<'_>,
    upto: usize,
) -> BTreeMap<i64, usize> {
    let gaps = crate::params::gaps(chart, series);
    let mut out = BTreeMap::new();
    for (k, col) in chart.columns.iter().enumerate() {
        for (level, kind) in col.marks() {
            let bar = if kind == col.kind { chart.fill_bar(k, level) } else { col.i0 };
            let skipped = gaps.get(k).is_some_and(|g| g.levels.contains(&level));
            if bar <= upto && !skipped {
                *out.entry(level).or_insert(0) += 1;
            }
        }
    }
    out
}

/// How a parabolic switch reads against the main 45° line standing at its bar (ch. 10,
/// combining parabolics with trend lines): a sell above a bullish support line only closes a
/// long, a buy below a bearish resistance line only closes a short; with the line, or with no
/// line standing, it reverses.
#[must_use]
pub fn switch_stance(
    switch: &Switch,
    mains: &[crate::trendlines::Line],
) -> crate::trendlines::Stance {
    use crate::trendlines::{Stance, Trend, main_at};
    let trend = main_at(mains, switch.bar).map(|line| line.trend);
    match (switch.side, trend) {
        (Side::Sell, Some(Trend::Bull)) => Stance::CloseLong,
        (Side::Buy, Some(Trend::Bear)) => Stance::CloseShort,
        (Side::Sell, Some(Trend::Bear) | None) => Stance::OpenShort,
        (Side::Buy, Some(Trend::Bull) | None) => Stance::OpenLong,
    }
}
