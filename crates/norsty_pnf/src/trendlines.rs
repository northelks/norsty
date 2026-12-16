//! 45° trend lines (book ch. 4).
//!
//! On the square grid of a P&F chart a 45° line rises (falls) one box per column: the price
//! keeps a bull trend while each reversal leaves it at least one box higher. A bullish
//! support line starts at the box below the low of an O column, a bearish resistance line at
//! the box above the high of an X column, and runs one box per column from there. The main
//! lines alternate: when the bullish support breaks, the bearish resistance is drawn from the
//! highest top that gives a line no column has broken, and the other way round. A break is
//! a column reaching the boxes the line runs through.
//!
//! Internal lines start from every reaction low of a bull trend (reaction high of a bear
//! trend) and mark support (resistance) closer to the price; touches strengthen a line.
//! Signals read against the main line (the chapter's signal rules): a buy above a bullish
//! support line opens a long, a sell there only closes one; a sell below a bearish resistance
//! line opens a short, a buy there only closes one. A shakeout is the first sell of a new
//! bull trend that leaves the support line intact (ch. 3).
//!
//! Each line knows the bar it was drawn at and the bar of its break, so a reader at bar `b`
//! sees only lines drawn by `b` and breaks known by `b`.

use serde::{Deserialize, Serialize};

use crate::construction::{Chart, Column, Kind};
use crate::patterns::{Event, Side, is_basic};

/// The trend a line marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Trend {
    Bull,
    Bear,
}

/// Where and when a line was broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Break {
    pub column: usize,
    /// The line's box in that column: the first box past the line.
    pub level: i64,
    pub bar: usize,
    /// How many boxes past the line the column went by the end of the column (known only
    /// once the column is complete; `bar` is when the break itself is known).
    pub depth: i64,
}

/// A 45° line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub trend: Trend,
    /// The column of the low (high) the line starts from.
    pub column: usize,
    /// The box the line runs through in that column: one below the low (above the high).
    pub level: i64,
    /// The bar from which the line can be drawn.
    pub drawn: usize,
    pub broken: Option<Break>,
    /// Reactions (O columns of a bull line, X columns of a bear line) that came back to the
    /// box next to the line without breaking it.
    pub touches: usize,
}

impl Line {
    /// The box the line runs through in column `c` (at or after its start).
    pub const fn at(&self, c: usize) -> i64 {
        let across = c as i64 - self.column as i64;
        match self.trend {
            Trend::Bull => self.level + across,
            Trend::Bear => self.level - across,
        }
    }

    /// Whether the line stands at bar `bar`: drawn by then and not yet broken.
    pub fn stands_at(&self, bar: usize) -> bool {
        self.drawn <= bar && self.broken.is_none_or(|b| bar < b.bar)
    }
}

/// How a signal reads against the main trend line (the chapter's signal rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stance {
    OpenLong,
    /// A sell above a bullish support line: close or reduce a long, do not go short.
    CloseLong,
    OpenShort,
    /// A buy below a bearish resistance line: close a short, do not go long.
    CloseShort,
}

/// How far column `col` goes past the line box `at`, counting that box (0: not at all).
const fn past(trend: Trend, col: &Column, at: i64) -> i64 {
    match trend {
        Trend::Bull => at - col.lo + 1,
        Trend::Bear => col.hi - at + 1,
    }
}

/// The line from column `j`'s extreme, before it is checked.
fn line_from(chart: &Chart, trend: Trend, j: usize, drawn: usize) -> Line {
    let col = chart.columns[j];
    let level = match trend {
        Trend::Bull => col.lo - 1,
        Trend::Bear => col.hi + 1,
    };
    Line { trend, column: j, level, drawn, broken: None, touches: 0 }
}

/// Column `k` as it stood at bar `bar`: only the boxes filled by then (a column still
/// growing, or on a 1-box chart a lone mark that a later step back joined).
fn column_by(chart: &Chart, k: usize, bar: usize) -> Column {
    let column = chart.columns[k];
    let mut filled = (column.lo..=column.hi).filter(|&level| chart.fill_bar(k, level) <= bar);
    let Some(first) = filled.next() else { return column };
    let (lo, hi) = filled.fold((first, first), |(lo, hi), level| (lo.min(level), hi.max(level)));
    Column { lo, hi, ..column }
}

/// Whether no column after the line's start, up to and including `last`, breaks it, as the
/// columns stood at bar `by` (`last` may grow after it).
fn unbroken_through(chart: &Chart, line: &Line, last: usize, by: usize) -> bool {
    (line.column + 1..=last).all(|c| past(line.trend, &column_by(chart, c, by), line.at(c)) <= 0)
}

/// Follows `line` from its start: counts touches and finds its break.
fn follow(chart: &Chart, mut line: Line) -> Line {
    for c in line.column + 1..chart.columns.len() {
        let col = chart.columns[c];
        let at = line.at(c);
        let depth = past(line.trend, &col, at);
        if depth > 0 {
            line.broken = Some(Break { column: c, level: at, bar: chart.fill_bar(c, at), depth });
            return line;
        }
        if depth == 0 && col.kind == anchor_kind(line.trend) {
            line.touches += 1;
        }
    }
    line
}

/// The extreme of the kind that anchors a `trend` line in column `j`, if it is one.
fn anchor_kind(trend: Trend) -> Kind {
    match trend {
        Trend::Bull => Kind::O,
        Trend::Bear => Kind::X,
    }
}

/// The best start for a new `trend` line among columns `range` that stays unbroken through
/// column `last`: the lowest bottom (highest top), the earliest of equals.
fn best_start(
    chart: &Chart,
    trend: Trend,
    range: std::ops::Range<usize>,
    last: usize,
    drawn: usize,
) -> Option<Line> {
    let kind = anchor_kind(trend);
    range
        .filter(|&j| chart.columns[j].kind == kind)
        .map(|j| line_from(chart, trend, j, drawn))
        .filter(|l| unbroken_through(chart, l, last, drawn))
        .min_by_key(|l| match trend {
            Trend::Bull => (l.level, l.column),
            Trend::Bear => (-l.level, l.column),
        })
}

/// The main 45° lines, alternating, starting at the first basic signal of `events`.
#[must_use]
pub fn main_lines(chart: &Chart, events: &[Event]) -> Vec<Line> {
    let Some(first) = events.iter().find(|e| is_basic(e.pattern)) else { return Vec::new() };
    let trend = match first.side {
        Side::Buy => Trend::Bull,
        Side::Sell => Trend::Bear,
    };
    let mut lines = Vec::new();
    // A chart that opens with a column of the trend's kind has no earlier extreme: its first
    // column's far end (the low of an opening X, the high of an opening O) anchors the line.
    let mut next =
        best_start(chart, trend, 0..first.column, first.column, first.bar).or_else(|| {
            let opening = line_from(chart, trend, 0, first.bar);
            unbroken_through(chart, &opening, first.column, first.bar).then_some(opening)
        });
    while let Some(line) = next.take() {
        let line = follow(chart, line);
        lines.push(line);
        let Some(b) = line.broken else { break };
        let opposite = match line.trend {
            Trend::Bull => Trend::Bear,
            Trend::Bear => Trend::Bull,
        };
        next = best_start(chart, opposite, line.column..b.column, b.column, b.bar);
    }
    lines
}

/// Internal lines: one from each reaction low inside a bull line's life (reaction high inside
/// a bear line's), drawn once the next column starts.
#[must_use]
pub fn internal_lines(chart: &Chart, mains: &[Line]) -> Vec<Line> {
    let mut out = Vec::new();
    for main in mains {
        let end = main.broken.map_or(chart.columns.len(), |b| b.column);
        let kind = anchor_kind(main.trend);
        for j in main.column + 1..end {
            if chart.columns[j].kind != kind || j + 1 >= chart.columns.len() {
                continue;
            }
            let drawn = chart.columns[j + 1].i0.max(main.drawn);
            let line = line_from(chart, main.trend, j, drawn);
            out.push(follow(chart, line));
        }
    }
    out
}

/// The main line standing at bar `bar`, if any.
#[must_use]
pub fn main_at(mains: &[Line], bar: usize) -> Option<&Line> {
    mains.iter().rev().find(|l| l.stands_at(bar))
}

/// How a signal reads against the main line standing when it became known.
#[must_use]
pub fn stance(event: &Event, mains: &[Line]) -> Option<Stance> {
    let line = main_at(mains, event.bar)?;
    Some(match (line.trend, event.side) {
        (Trend::Bull, Side::Buy) => Stance::OpenLong,
        (Trend::Bull, Side::Sell) => Stance::CloseLong,
        (Trend::Bear, Side::Sell) => Stance::OpenShort,
        (Trend::Bear, Side::Buy) => Stance::CloseShort,
    })
}

/// Shakeouts: the first basic sell (buy) after a bull (bear) line is drawn that leaves the
/// line standing.
#[must_use]
pub fn shakeouts(events: &[Event], mains: &[Line]) -> Vec<Event> {
    let mut out = Vec::new();
    for line in mains {
        let against = match line.trend {
            Trend::Bull => Side::Sell,
            Trend::Bear => Side::Buy,
        };
        let first = events
            .iter()
            .filter(|e| is_basic(e.pattern) && e.bar >= line.drawn)
            .find(|e| e.side == against);
        if let Some(e) = first
            && line.stands_at(e.bar)
        {
            out.push(*e);
        }
    }
    out
}

/// Whether a break came with a signal its way (the chapter's guidelines): at the break or
/// within `near` boxes of it in the same column, or as the next basic signal after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Confirmation {
    AtBreak,
    After {
        bar: usize,
    },
    /// No signal: judge by the width of the pattern or by the depth of the break.
    None,
}

#[must_use]
pub fn confirmation(line: &Line, events: &[Event], near: i64) -> Option<Confirmation> {
    let b = line.broken?;
    let side = match line.trend {
        Trend::Bull => Side::Sell,
        Trend::Bear => Side::Buy,
    };
    let basic = |e: &&Event| is_basic(e.pattern);
    let at = events
        .iter()
        .filter(basic)
        .any(|e| e.side == side && e.column == b.column && (e.level - b.level).abs() <= near);
    if at {
        return Some(Confirmation::AtBreak);
    }
    let next = events.iter().filter(basic).find(|e| e.bar > b.bar);
    Some(match next {
        Some(e) if e.side == side => Confirmation::After { bar: e.bar },
        Some(_) | None => Confirmation::None,
    })
}

/// How strong a 45° line is at a bar (ch. 4, measuring the strength of 45° lines): every
/// touch confirms it, near touches count too, and internal lines clustered around it make the
/// area stronger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Strength {
    /// Reactions that came back to the box next to the line and held.
    pub touches: usize,
    /// Reactions that stopped one box short of that.
    pub near: usize,
    /// Other lines standing within [`CLUSTER_BOXES`] of it in the current column.
    pub cluster: usize,
}

/// How close two lines run to count as a cluster.
pub const CLUSTER_BOXES: i64 = 2;

impl Strength {
    /// One number to rank lines by: a touch counts twice a near touch or a line nearby.
    #[must_use]
    pub const fn score(&self) -> usize {
        2 * self.touches + self.near + self.cluster
    }
}

/// The column that is current at bar `bar`: the last one started by then.
fn column_at(chart: &Chart, bar: usize) -> Option<usize> {
    chart.columns.iter().rposition(|c| c.i0 <= bar)
}

/// The strength of `line` as known at bar `bar`: reactions counted only once complete (the
/// next column started by then) and before the line broke; `others` are the lines it may
/// cluster with (the internal lines, and the main ones).
#[must_use]
pub fn strength(chart: &Chart, line: &Line, others: &[Line], bar: usize) -> Strength {
    let anchor = anchor_kind(line.trend);
    let last = column_at(chart, bar).unwrap_or(0);
    let mut strength = Strength { touches: 0, near: 0, cluster: 0 };
    for c in line.column + 1..last {
        if line.broken.is_some_and(|b| b.column <= c) {
            break;
        }
        let column = &chart.columns[c];
        if column.kind != anchor {
            continue;
        }
        match past(line.trend, column, line.at(c)) {
            0 => strength.touches += 1,
            -1 => strength.near += 1,
            _ => {}
        }
    }
    strength.cluster = others
        .iter()
        .filter(|other| **other != *line && other.stands_at(bar) && other.column < last)
        .filter(|other| (other.at(last) - line.at(last)).abs() <= CLUSTER_BOXES)
        .count();
    strength
}

/// The strongest line standing at bar `bar` among `mains` and `internals`, with its strength:
/// an internal line touched often may outrank the main line.
#[must_use]
pub fn strongest_at(
    chart: &Chart,
    mains: &[Line],
    internals: &[Line],
    bar: usize,
) -> Option<(Line, Strength)> {
    let all: Vec<Line> = mains.iter().chain(internals).copied().collect();
    all.iter()
        .filter(|line| line.stands_at(bar))
        .map(|line| (*line, strength(chart, line, &all, bar)))
        // The main line wins a tie: it is listed first and `max_by_key` keeps the last.
        .rev()
        .max_by_key(|(_, s)| s.score())
}

/// A parallel on the other side of the price (bullish resistance to a bull line, bearish
/// support to a bear line), by the rule the chapter takes from Aby and then relaxes: look left
/// from column `upto` for the longest reaction column inside the line's life and run the
/// parallel through the top (bottom) of the column just after it. The book asks for judgement
/// when that line cuts the price; the result says so through its break, and a caller can
/// call again with an earlier `upto` to look further left.
#[must_use]
pub fn parallel(chart: &Chart, line: &Line, upto: usize) -> Option<Line> {
    let end = line.broken.map_or(chart.columns.len(), |b| b.column).min(upto + 1);
    let reaction = anchor_kind(line.trend);
    let wall = (line.column + 1..end.saturating_sub(1))
        .filter(|&j| chart.columns[j].kind == reaction)
        .max_by_key(|&j| (chart.columns[j].size(), j))?;
    let start = wall + 1;
    let col = chart.columns[start];
    // The parallel keeps the line's trend (and so its slope) and runs through the box past
    // the far end of the column after the wall.
    let level = match line.trend {
        Trend::Bull => col.hi + 1,
        Trend::Bear => col.lo - 1,
    };
    let drawn = chart.columns.get(start + 1).map_or(col.i1, |next| next.i0);
    let mut parallel =
        Line { trend: line.trend, column: start, level, drawn, broken: None, touches: 0 };
    for c in start + 1..chart.columns.len() {
        let at = parallel.at(c);
        let col = chart.columns[c];
        let depth = match line.trend {
            Trend::Bull => col.hi - at + 1,
            Trend::Bear => at - col.lo + 1,
        };
        if depth > 0 {
            parallel.broken =
                Some(Break { column: c, level: at, bar: chart.fill_bar(c, at), depth });
            break;
        }
        if depth == 0 && col.kind != reaction {
            parallel.touches += 1;
        }
    }
    Some(parallel)
}
