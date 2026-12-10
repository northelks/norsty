//! Price targets (book ch. 5): vertical and horizontal counts, their life, risk and reward.
//!
//! A count projects a thrust or a congestion by the reversal. On the box grid the
//! projection is plain level arithmetic on both scales: `boxes * reversal` levels from the
//! anchor. On a fixed scale that is `boxes * box * reversal` in price; on a percentage scale
//! it is the chapter's log rule, `exp(ln(anchor) ± boxes * reversal * ln(1 + box))`.
//!
//! - Vertical (charts with a reversal of two or more): the length of a completed column
//!   times the reversal, from the far end of the column before it. Only some columns count:
//!   the first move off a bottom or a top and off mini-bottoms and mini-tops (an O column
//!   below the previous O, an X column above the previous X), the second move when the first
//!   was short and the second base is at or one box past the first, and breakout columns
//!   (a triple or wider breakout).
//! - Horizontal (reversal of two or more): the width of a pattern with an entry wall and an
//!   exit column the other way, times the reversal, from the pattern's low (high). Wider
//!   patterns behind the same exit give further counts.
//! - Horizontal on 1-box charts: the width of the row with most boxes across a congestion,
//!   from that row, toward the breakout.
//!
//! A count lives through stages, each with its bar: established (the column length or the
//! width is fixed), activated (the price goes beyond the counted column or the pattern),
//! achieved (the target box is filled) or negated (the price goes beyond the anchor
//! the other way). Nothing here reads a bar after the stage it records.

use serde::{Deserialize, Serialize};

use crate::construction::{Chart, Column, Kind, Scale, ScaleKind};
use crate::patterns::{Event, Pattern, Side};

/// Which column a vertical count was taken from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Basis {
    /// The first move off a bottom (top), or off a mini-bottom (mini-top) inside a trend.
    FirstMove,
    /// The second move off a bottom (top) after a short first move.
    SecondMove,
    /// A breakout column that changed the look of the chart.
    Breakout,
}

/// How a count was measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Measure {
    Vertical {
        basis: Basis,
    },
    /// Columns from the entry wall to the exit column, both counted.
    Horizontal {
        entry: usize,
    },
    /// The 1-box count across the row with most boxes: `row` is that level.
    Row {
        row: i64,
    },
}

/// A price target and its life.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Count {
    pub measure: Measure,
    /// Buy: an upside count; Sell: a downside count.
    pub side: Side,
    /// The counted column (vertical) or the exit column (horizontal).
    pub column: usize,
    /// Boxes in the column or columns across the pattern.
    pub boxes: i64,
    /// The level the projection starts from.
    pub anchor: i64,
    pub target: i64,
    /// The level whose filling activates the count: the entry of a trade on it.
    pub entry: i64,
    /// Two stop levels from the chapter's risk rules: the box where the first opposite
    /// signal would come, and the box past the anchor, where the count is negated.
    pub stops: [i64; 2],
    pub established: usize,
    pub activated: Option<usize>,
    pub achieved: Option<usize>,
    pub negated: Option<usize>,
}

impl Count {
    /// Reward over risk for each stop, in price (the chapter's risk:reward ratio).
    #[must_use]
    pub fn reward_to_risk(&self, scale: &Scale) -> [f64; 2] {
        let price = |l: i64| scale.price(l);
        let reward = (price(self.target) - price(self.entry)).abs();
        self.stops.map(|s| {
            let risk = (price(self.entry) - price(s)).abs();
            if risk > 0.0 { reward / risk } else { f64::INFINITY }
        })
    }

    /// A downside target at or below zero on a fixed scale: the chapter's impossible count,
    /// a sign the column or the box size is wrong.
    #[must_use]
    pub fn impossible(&self, scale: &Scale) -> bool {
        matches!(scale.kind, ScaleKind::Fixed) && scale.price(self.target) <= 0.0
    }

    /// Whether the count is live at bar `bar`: established, not yet achieved or negated.
    #[must_use]
    pub fn open_at(&self, bar: usize) -> bool {
        self.established <= bar
            && self.achieved.is_none_or(|b| bar < b)
            && self.negated.is_none_or(|b| bar < b)
    }
}

/// The far edge of a column in its direction: the top of an X, the bottom of an O.
const fn edge(c: &Column) -> i64 {
    match c.kind {
        Kind::X => c.hi,
        Kind::O => c.lo,
    }
}

/// The near edge: the bottom of an X, the top of an O.
const fn base(c: &Column) -> i64 {
    match c.kind {
        Kind::X => c.lo,
        Kind::O => c.hi,
    }
}

/// Whether `a` is beyond `b` toward `side`.
const fn beyond(side: Side, a: i64, b: i64) -> bool {
    match side {
        Side::Buy => a > b,
        Side::Sell => a < b,
    }
}

const fn toward(side: Side, level: i64, by: i64) -> i64 {
    match side {
        Side::Buy => level + by,
        Side::Sell => level - by,
    }
}

/// The first bar from `after` on at which the price stands at or past box `level` toward
/// `side`, looking at columns from `from` on. A column that started already past the level
/// (it was passed in an earlier column) counts from its first bar.
fn first_reach(chart: &Chart, from: usize, side: Side, level: i64, after: usize) -> Option<usize> {
    (from..chart.columns.len()).find_map(|c| {
        let col = chart.columns[c];
        let reaches = match side {
            Side::Buy => col.hi >= level && (col.is_x() || col.osb),
            Side::Sell => col.lo <= level && (!col.is_x() || col.osb),
        };
        let fill =
            if (col.lo..=col.hi).contains(&level) { chart.fill_bar(c, level) } else { col.i0 };
        (reaches && col.i1 >= after).then_some(fill.max(after))
    })
}

/// Follows a count from its establishment: activation, then achievement or negation.
fn live(chart: &Chart, mut count: Count, from: usize) -> Count {
    let against = count.side.opposite();
    let negation = toward(against, count.anchor, 1);
    let negated = first_reach(chart, from, against, negation, count.established);
    count.activated = first_reach(chart, from, count.side, count.entry, count.established)
        .filter(|&a| negated.is_none_or(|n| a < n));
    if let Some(a) = count.activated {
        count.achieved = first_reach(chart, from, count.side, count.target, a)
            .filter(|&t| negated.is_none_or(|n| t < n));
    }
    count.negated = negated.filter(|&n| count.achieved.is_none_or(|t| n < t));
    count
}

/// Every count of chapter 5 on `chart`, in the order they were established.
#[must_use]
pub fn find(chart: &Chart, events: &[Event]) -> Vec<Count> {
    let mut counts = if chart.reversal >= 2 {
        let mut v = vertical(chart, events);
        v.extend(horizontal(chart));
        v
    } else {
        one_box(chart, events)
    };
    counts.sort_by_key(|c| (c.established, c.column));
    counts
}

/// Vertical counts.
#[must_use]
pub fn vertical(chart: &Chart, events: &[Event]) -> Vec<Count> {
    let cols = &chart.columns;
    let rev = chart.reversal;
    let mut out: Vec<Count> = Vec::new();
    // A column is complete once the next one starts; the last column is still growing.
    for k in 1..cols.len().saturating_sub(1) {
        let (col, before) = (cols[k], cols[k - 1]);
        let side = Side::of(col.kind);
        // The base before it went past the base before that: a bottom (top) or a mini-bottom
        // (mini-top); at the start of the chart the first base counts as a bottom.
        let first =
            k == 1 || (k >= 3 && beyond(side.opposite(), edge(&before), edge(&cols[k - 3])));
        let short = |c: &Column| c.size() <= rev + 1;
        let second = !first
            && k >= 3
            && out.iter().any(|p| {
                p.column == k - 2
                    && matches!(p.measure, Measure::Vertical { basis: Basis::FirstMove })
            })
            && short(&cols[k - 2])
            && {
                let shift = match side {
                    Side::Buy => edge(&before) - edge(&cols[k - 3]),
                    Side::Sell => edge(&cols[k - 3]) - edge(&before),
                };
                (0..=1).contains(&shift)
            };
        let breakout = events.iter().any(|e| {
            e.column == k && matches!(e.pattern, Pattern::Triple | Pattern::Multiple { .. })
        });
        let basis = if first {
            Basis::FirstMove
        } else if second {
            Basis::SecondMove
        } else if breakout {
            Basis::Breakout
        } else {
            continue;
        };
        let boxes = col.size();
        let anchor = edge(&before);
        let next = cols[k + 1];
        let count = Count {
            measure: Measure::Vertical { basis },
            side,
            column: k,
            boxes,
            anchor,
            target: toward(side, anchor, boxes * rev),
            entry: toward(side, edge(&col), 1),
            // The first opposite signal: past the end of the correction column.
            stops: [toward(side.opposite(), edge(&next), 1), toward(side.opposite(), anchor, 1)],
            established: next.i0,
            activated: None,
            achieved: None,
            negated: None,
        };
        out.push(live(chart, count, k + 1));
    }
    out
}

/// Horizontal counts on charts with a reversal of two or more: for each exit column, every
/// entry wall to its left that covers the breakout row with nothing in between reaching it.
#[must_use]
pub fn horizontal(chart: &Chart) -> Vec<Count> {
    let cols = &chart.columns;
    let rev = chart.reversal;
    let mut out = Vec::new();
    for x in 3..cols.len() {
        let exit = cols[x];
        let side = Side::of(exit.kind);
        // The furthest any column between the wall and the exit reached toward the exit's
        // side, and the pattern's extreme the other way.
        let mut reach: Option<i64> = None;
        let mut low = base(&exit);
        for e in (0..x).rev() {
            let col = cols[e];
            let far = match side {
                Side::Buy => col.hi,
                Side::Sell => col.lo,
            };
            let near = match side {
                Side::Buy => col.lo,
                Side::Sell => col.hi,
            };
            if col.kind != exit.kind
                && x - e >= 3
                && let Some(r) = reach
                && beyond(side, far, r)
                && beyond(side, edge(&exit), r)
            {
                let width = (x - e + 1) as i64;
                let pattern_low = if beyond(side.opposite(), near, low) { near } else { low };
                let entry = toward(side, r, 1);
                let bar = chart.fill_bar(x, entry);
                let count = Count {
                    measure: Measure::Horizontal { entry: e },
                    side,
                    column: x,
                    boxes: width,
                    anchor: pattern_low,
                    target: toward(side, pattern_low, width * rev),
                    entry,
                    stops: [
                        toward(side.opposite(), edge(&cols[x - 1]), 1),
                        toward(side.opposite(), pattern_low, 1),
                    ],
                    established: bar,
                    activated: None,
                    achieved: None,
                    negated: None,
                };
                out.push(live(chart, count, x));
            }
            reach = Some(reach.map_or(far, |r| if beyond(side, far, r) { far } else { r }));
            if beyond(side.opposite(), near, low) {
                low = near;
            }
            if reach.is_some_and(|r| !beyond(side, edge(&exit), r)) {
                break;
            }
        }
    }
    out
}

/// 1-box counts across the row with most boxes of the congestion each semi-catapult breaks.
#[must_use]
pub fn one_box(chart: &Chart, events: &[Event]) -> Vec<Count> {
    let cols = &chart.columns;
    let mut out = Vec::new();
    for e in events {
        let Pattern::SemiCatapult { width } = e.pattern else { continue };
        let span = e.column - width..e.column;
        let lo = span.clone().map(|j| cols[j].lo).min().unwrap_or(e.level);
        let hi = span.clone().map(|j| cols[j].hi).max().unwrap_or(e.level);
        // The row crossed most often; of equals, the one nearest the middle, then the lower.
        let filled =
            |row: i64| span.clone().filter(move |&j| cols[j].lo <= row && row <= cols[j].hi);
        let middle = lo + hi;
        let Some(row) = (lo..=hi).max_by_key(|&r| (filled(r).count(), -(2 * r - middle).abs(), -r))
        else {
            continue;
        };
        let (first, last) = (filled(row).next(), filled(row).next_back());
        let (Some(first), Some(last)) = (first, last) else { continue };
        let boxes = (last - first + 1) as i64;
        let pattern_low = match e.side {
            Side::Buy => lo,
            Side::Sell => hi,
        };
        // A 1-box count is negated past the pattern, not past its row: follow it with the
        // pattern's far end as the anchor, then put the row back.
        let count = Count {
            measure: Measure::Row { row },
            side: e.side,
            column: e.column,
            boxes,
            anchor: pattern_low,
            target: toward(e.side, row, boxes),
            entry: e.level,
            stops: [toward(e.side.opposite(), row, 1), toward(e.side.opposite(), pattern_low, 1)],
            established: e.bar,
            activated: None,
            achieved: None,
            negated: None,
        };
        let mut counted = live(chart, count, e.column);
        counted.anchor = row;
        out.push(counted);
    }
    out
}

/// Counts whose targets lie within `within_pct` percent of each other, among those open at
/// bar `bar`, grouped from the nearest target outward. Clusters make a target area likelier.
#[must_use]
pub fn clusters(chart: &Chart, counts: &[Count], bar: usize, within_pct: f64) -> Vec<Vec<Count>> {
    let mut open: Vec<Count> = counts.iter().copied().filter(|c| c.open_at(bar)).collect();
    open.sort_by(|a, b| chart.scale.price(a.target).total_cmp(&chart.scale.price(b.target)));
    let mut groups: Vec<Vec<Count>> = Vec::new();
    for c in open {
        let p = chart.scale.price(c.target);
        match groups.last_mut() {
            Some(g)
                if g.last().is_some_and(|l| {
                    let q = chart.scale.price(l.target);
                    q > 0.0 && (p - q).abs() / q * 100.0 <= within_pct
                }) =>
            {
                g.push(c);
            }
            Some(_) | None => groups.push(vec![c]),
        }
    }
    groups.retain(|g| g.len() >= 2);
    groups
}

/// Fibonacci retracements of a move from `from` to `to` (prices): 38.2%, 50% and 61.8%
/// back, the levels the chapter compares with counts.
#[must_use]
pub fn retracements(from: f64, to: f64) -> [(f64, f64); 3] {
    [0.382, 0.5, 0.618].map(|r| (r, to - (to - from) * r))
}
