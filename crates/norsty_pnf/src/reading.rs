//! Reading a chart in the book's order (ch. 11, chart examples).
//!
//! The worked examples read every chart the same way: first the 45° lines that carve it into
//! bull and bear sections (main and internal), then the counts (met, exceeded, cancelled,
//! still open), then the signals and patterns, judged against the trend. [`read`] gathers
//! that into one snapshot of a chart as built, for the Terminal, the MCP server and
//! strategies.
//!
//! The snapshot describes the chart's last bar. Build the chart from the bars known at the
//! moment of reading (for instance with [`crate::Live`]); a chart built on later bars would
//! show a current column that was not there yet.

use serde::Serialize;

use crate::construction::{Chart, Kind, Scale};
use crate::counts::{self, Count};
use crate::patterns::{self, Event, Rules, Side};
use crate::trendlines::{self, Line, Stance, Trend};

/// One reading of a chart.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    /// The last bar the chart holds.
    pub bar: usize,
    /// The main 45° line standing now.
    pub trend: Option<Line>,
    /// Internal lines standing now.
    pub internals: Vec<Line>,
    /// The last basic signal (the chart is bullish after a buy, bearish after a sell).
    pub last_signal: Option<Event>,
    /// How that signal reads against the main line.
    pub stance: Option<Stance>,
    /// Every event of chapter 3, in the order they became known.
    pub events: Vec<Event>,
    /// Counts still open (established, neither met nor cancelled).
    pub open_counts: Vec<Count>,
    /// Counts met and counts cancelled so far.
    pub achieved: Vec<Count>,
    pub negated: Vec<Count>,
    /// The current column.
    pub column: Option<Current>,
    /// The chart's scale, to turn levels into prices.
    pub scale: Scale,
}

/// The column being built at the last bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Current {
    pub index: usize,
    pub kind: Kind,
    /// The top of an X column, the bottom of an O column.
    pub edge: i64,
    /// Whether it went past the previous column of its kind.
    pub beyond_previous: bool,
}

impl Reading {
    /// The chart's side: the side of its last basic signal.
    #[must_use]
    pub fn side(&self) -> Option<Side> {
        self.last_signal.map(|e| e.side)
    }
}

const fn basic(e: &Event) -> bool {
    matches!(
        e.pattern,
        patterns::Pattern::Double
            | patterns::Pattern::Triple
            | patterns::Pattern::Multiple { .. }
            | patterns::Pattern::SemiCatapult { .. }
    )
}

/// Reads a chart at its last bar.
#[must_use]
pub fn read(chart: &Chart, rules: &Rules) -> Reading {
    let bar = chart.columns.iter().map(|c| c.i1).max().unwrap_or(0);
    let events = patterns::find(chart, rules);
    let mains = trendlines::main_lines(chart, &events);
    let internals: Vec<Line> = trendlines::internal_lines(chart, &mains)
        .into_iter()
        .filter(|l| l.stands_at(bar))
        .collect();
    let trend = trendlines::main_at(&mains, bar).copied();
    let last_signal = events.iter().rev().find(|e| basic(e)).copied();
    let stance = last_signal.and_then(|e| trendlines::stance(&e, &mains));
    let all = counts::find(chart, &events);
    let open_counts = all.iter().copied().filter(|c| c.open_at(bar)).collect();
    let achieved = all.iter().copied().filter(|c| c.achieved.is_some()).collect();
    let negated = all.iter().copied().filter(|c| c.negated.is_some()).collect();
    let column = chart.columns.last().map(|last| {
        let n = chart.columns.len();
        let edge = match last.kind {
            Kind::X => last.hi,
            Kind::O => last.lo,
        };
        let beyond_previous = n >= 3 && {
            let prev = chart.columns[n - 3];
            match last.kind {
                Kind::X => last.hi > prev.hi,
                Kind::O => last.lo < prev.lo,
            }
        };
        Current { index: n - 1, kind: last.kind, edge, beyond_previous }
    });
    Reading {
        bar,
        trend,
        internals,
        last_signal,
        stance,
        events,
        open_counts,
        achieved,
        negated,
        column,
        scale: chart.scale,
    }
}

/// Whether a reading's trend agrees with a side.
#[must_use]
pub fn trend_agrees(reading: &Reading, side: Side) -> bool {
    reading.trend.is_some_and(|l| {
        matches!((l.trend, side), (Trend::Bull, Side::Buy) | (Trend::Bear, Side::Sell))
    })
}

/// A price chart read next to its relative-strength chart (ch. 7): the RS chart has its own
/// lines, signals, stance and counts, read the same way; a buy on the price chart means more
/// when the RS chart is on a buy too (the stock outperforms as it rises).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Readings {
    pub price: Reading,
    pub relative: Reading,
}

impl Readings {
    /// Whether the price chart's side and the RS chart's side are the same.
    #[must_use]
    pub fn agree(&self) -> bool {
        self.price.side().is_some() && self.price.side() == self.relative.side()
    }
}

/// Reads `price` and `relative` (its relative-strength chart, built from the bars known at the
/// same moment, see [`crate::indicators::chart`]) at their last bars.
#[must_use]
pub fn read_with_relative(price: &Chart, relative: &Chart, rules: &Rules) -> Readings {
    Readings { price: read(price, rules), relative: read(relative, rules) }
}
