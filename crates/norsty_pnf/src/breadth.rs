//! Market breadth from P&F charts (book ch. 9).
//!
//! Each constituent of an index gets a P&F chart (3-box, one percentage box for all, so the
//! charts share a time horizon), and every bar the share of constituents in some state is
//! taken:
//!
//! - Bullish Percent: the last basic signal was a buy, however many columns back;
//! - Bullish Trend Percent: the price stands above a 45° bullish support line (lasts longer
//!   than a signal, so the line is calmer);
//! - X-Column Percent: the current column is a column of Xs (the quickest of the three).
//!
//! The line is read by zones: above 70 overbought (a strong trend can stay there), below 30
//! oversold (short-lived), 50 the dividing line between bull and bear; it is also drawn as a
//! P&F chart itself ([`crate::indicators::chart`]) and read with the usual signals.
//!
//! Membership changes over time, so each constituent says over which bars it counts; the
//! list must hold the members as they were, not today's (survivorship).

use serde::{Deserialize, Serialize};

use crate::construction::Chart;
use crate::patterns::{Event, Pattern, Side};
use crate::trendlines::{Line, Trend, main_at};

/// One constituent, on the bar numbers shared by the whole index.
#[derive(Debug, Clone, PartialEq)]
pub struct Constituent {
    pub chart: Chart,
    /// Chapter 3 events of the chart.
    pub events: Vec<Event>,
    /// Chapter 4 main lines of the chart.
    pub mains: Vec<Line>,
    /// The first and last bar at which it belonged to the index.
    pub member_from: usize,
    pub member_to: usize,
}

/// What a breadth line counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Measure {
    BullishPercent,
    BullishTrendPercent,
    XColumnPercent,
}

const fn basic(p: Pattern) -> bool {
    matches!(p, Pattern::Double | Pattern::Triple | Pattern::Multiple { .. })
}

/// Whether a constituent counts as bullish at bar `bar`; `None` when it has no state yet
/// (no signal, no line or no column), which leaves it out of the share.
fn bullish(c: &Constituent, measure: Measure, bar: usize) -> Option<bool> {
    match measure {
        Measure::BullishPercent => {
            c.events.iter().rfind(|e| basic(e.pattern) && e.bar <= bar).map(|e| e.side == Side::Buy)
        }
        Measure::BullishTrendPercent => main_at(&c.mains, bar).map(|l| l.trend == Trend::Bull),
        Measure::XColumnPercent => {
            // The column at a bar is the latest one started by then.
            c.chart.columns.iter().rfind(|col| col.i0 <= bar).map(|col| col.is_x())
        }
    }
}

/// The breadth line over bars `0..bars`: the percentage of members with a state that are
/// bullish; NaN where no member has a state.
#[must_use]
pub fn line(constituents: &[Constituent], measure: Measure, bars: usize) -> Vec<f64> {
    (0..bars)
        .map(|bar| {
            let states = constituents
                .iter()
                .filter(|c| c.member_from <= bar && bar <= c.member_to)
                .filter_map(|c| bullish(c, measure, bar));
            let (up, all) = states.fold((0usize, 0usize), |(u, a), b| (u + usize::from(b), a + 1));
            if all == 0 { f64::NAN } else { up as f64 / all as f64 * 100.0 }
        })
        .collect()
}

/// The zone of a breadth value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Zone {
    /// 70 and above.
    Overbought,
    /// 50 to 70.
    Bull,
    /// 30 to 50.
    Bear,
    /// Below 30.
    Oversold,
}

#[must_use]
pub fn zone(value: f64) -> Zone {
    if value >= 70.0 {
        Zone::Overbought
    } else if value >= 50.0 {
        Zone::Bull
    } else if value >= 30.0 {
        Zone::Bear
    } else {
        Zone::Oversold
    }
}

/// A crossing of 30, 50 or 70.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Crossing {
    pub bar: usize,
    pub level: f64,
    pub upward: bool,
}

/// Every crossing of the 30, 50 and 70 levels, in order; a value exactly on a level counts as
/// above it.
#[must_use]
pub fn crossings(values: &[f64]) -> Vec<Crossing> {
    let mut out = Vec::new();
    let mut last: Option<f64> = None;
    for (bar, &v) in values.iter().enumerate() {
        if !v.is_finite() {
            continue;
        }
        if let Some(prev) = last {
            for level in [30.0, 50.0, 70.0] {
                if prev < level && v >= level {
                    out.push(Crossing { bar, level, upward: true });
                } else if prev >= level && v < level {
                    out.push(Crossing { bar, level, upward: false });
                }
            }
        }
        last = Some(v);
    }
    out
}
