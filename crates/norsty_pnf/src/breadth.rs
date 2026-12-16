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

impl Constituent {
    /// A member drawn on the chapter's terms: 3-box, log scale, `box_pct` percent. The box is
    /// the index's sensitivity (ch. 9): a smaller one reverses members' signals more often and
    /// makes the breadth line quicker; every member of one line takes the same box.
    pub fn drawn(
        closes: &[f64],
        box_pct: f64,
        member_from: usize,
        member_to: usize,
    ) -> Result<Self, crate::construction::BuildError> {
        let series =
            crate::construction::Series { close: closes, high: None, low: None, open: None };
        let chart = crate::construction::build(
            series,
            box_pct,
            3,
            crate::construction::Method::Close,
            crate::construction::ScaleKind::Pct,
        )?;
        let events = crate::patterns::find(&chart, &crate::patterns::Rules::default());
        let mains = crate::trendlines::main_lines(&chart, &events);
        Ok(Self { chart, events, mains, member_from, member_to })
    }
}

/// Whether the members of a breadth line are those of their time or today's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Survivorship {
    /// Each member counts over the bars it belonged to the index.
    Free,
    /// Members chosen as they stand now (our own universe, with no history of membership):
    /// those that fell out of the market are missing, so the line leans bullish.
    Biased,
}

/// A breadth line and how far its members can be trusted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BreadthLine {
    pub measure: Measure,
    pub values: Vec<f64>,
    pub survivorship: Survivorship,
}

/// [`line`] with its survivorship marked, as every breadth result must be.
#[must_use]
pub fn marked_line(
    constituents: &[Constituent],
    measure: Measure,
    bars: usize,
    survivorship: Survivorship,
) -> BreadthLine {
    BreadthLine { measure, values: line(constituents, measure, bars), survivorship }
}

/// A breadth line as a P&F chart of its own (ch. 9): `points` a box on the 0..100 scale and
/// the usual reversal; read with the usual signals.
pub fn chart(
    values: &[f64],
    points: f64,
    reversal: i64,
) -> Result<Option<Chart>, crate::construction::BuildError> {
    crate::indicators::chart(values, points, reversal, crate::construction::ScaleKind::Fixed)
}

/// A divergence of the breadth line from its index (ch. 9): the index makes a new high (low)
/// over its last `window` bars while the line stays below (above) where it stood at the
/// index's previous such high (low), with the line in the 30 to 70 trend change area; a
/// warning, not a signal.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Divergence {
    pub bar: usize,
    /// Weakness of a rise (the index higher, the line lower), or strength of a fall.
    pub weak_rise: bool,
}

/// The divergences of `values` from `index` (one value per bar each), each known at its bar.
#[must_use]
pub fn divergences(index: &[f64], values: &[f64], window: usize) -> Vec<Divergence> {
    let mut out = Vec::new();
    let (mut last_high, mut last_low): (Option<usize>, Option<usize>) = (None, None);
    let n = index.len().min(values.len());
    for bar in window..n {
        let before = &index[bar - window..bar];
        let value = values[bar];
        if !value.is_finite() {
            continue;
        }
        let middle = (30.0..=70.0).contains(&value);
        if before.iter().all(|&p| index[bar] > p) {
            if let Some(previous) = last_high
                && middle
                && values[previous].is_finite()
                && value < values[previous]
                && index[bar] > index[previous]
            {
                out.push(Divergence { bar, weak_rise: true });
            }
            last_high = Some(bar);
        }
        if before.iter().all(|&p| index[bar] < p) {
            if let Some(previous) = last_low
                && middle
                && values[previous].is_finite()
                && value > values[previous]
                && index[bar] < index[previous]
            {
                out.push(Divergence { bar, weak_rise: false });
            }
            last_low = Some(bar);
        }
    }
    out
}
