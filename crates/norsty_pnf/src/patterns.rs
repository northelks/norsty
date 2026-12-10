//! Patterns and signals (book ch. 3), found on a built chart.
//!
//! Every signal is a breakout: an X above an earlier X column or an O below an earlier O
//! column. The named patterns of the chapter are read around those breakouts:
//!
//! - double, triple and multiple tops and bottoms (3-box charts, any reversal above 1);
//! - the slope of the pattern before the breakout: upside, downside and symmetrical
//!   triangles;
//! - the 3-box catapult: a triple or wider breakout of one to three boxes, a pullback into
//!   the pattern without an opposite signal, and a second breakout above the first;
//! - traps: a signal reversed by the opposite signal before any further signal its way, and
//!   broadening patterns, a trap that is itself trapped;
//! - bearish and bullish patterns reversed: a run of lower highs and lower lows (or higher
//!   highs and higher lows) broken by a buy (or a sell);
//! - high and low poles: a column that clears the earlier ones by at least three boxes, then
//!   a column back that retraces more than half of it; opposing poles close together;
//! - on 1-box charts, semi-catapults: a breakout above the highest X (below the lowest O)
//!   of the columns to its left, graded by the width of that congestion.
//!
//! An event carries the bar at which its trigger box was filled: nothing in it depends on a
//! later bar, so the events of a chart built on the first `n` bars are exactly the events
//! of the whole chart that were known before bar `n`.

use serde::{Deserialize, Serialize};

use crate::construction::{Chart, Column, Kind};

/// The side a signal points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    Buy,
    Sell,
}

impl Side {
    pub const fn of(kind: Kind) -> Self {
        match kind {
            Kind::X => Self::Buy,
            Kind::O => Self::Sell,
        }
    }

    pub const fn opposite(self) -> Self {
        match self {
            Self::Buy => Self::Sell,
            Self::Sell => Self::Buy,
        }
    }
}

/// How a basic signal stands against the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Context {
    /// The first signal of the chart.
    First,
    /// The same side as the signal before: the trend goes on.
    Continuation,
    /// The opposite side: a change of mood, to be treated with caution.
    Reversal,
}

/// The slope of the pattern a breakout leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Triangle {
    /// Rising bottoms: demand comes in higher on each reaction.
    Upside,
    /// Falling tops: supply comes in lower each time.
    Downside,
    /// Rising bottoms and falling tops: uncertainty.
    Symmetrical,
}

/// The patterns of chapter 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pattern {
    /// A breakout of the previous column of its kind only.
    Double,
    /// A breakout of two earlier columns of its kind at the same level.
    Triple,
    /// A breakout of `tops` (three or more) earlier columns at the same level.
    Multiple { tops: usize },
    /// The second breakout of a catapult.
    Catapult,
    /// A signal reversed by the opposite one before any further signal its way; the event
    /// is the reversing signal, `side` its side.
    Trap,
    /// A trap whose first signal was itself the reversing signal of a trap.
    Broadening,
    /// A run of `columns` with lower highs and lower lows (a buy) or higher highs and higher
    /// lows (a sell), broken against its trend.
    PatternReversed { columns: usize },
    /// A pole: `boxes` beyond the earlier columns, retraced by more than half; the event is
    /// the box that passes the half. A high pole is a sell, a low pole a buy.
    Pole { boxes: i64, opposing: bool },
    /// A 1-box breakout above (below) the congestion of `width` columns to its left; the
    /// wider, the stronger (two or three columns: a weak, "all is well" signal).
    SemiCatapult { width: usize },
}

/// One event: what, which way, and when it became known.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub pattern: Pattern,
    pub side: Side,
    /// The column that holds the trigger box.
    pub column: usize,
    /// The level of the trigger box.
    pub level: i64,
    /// The bar that filled the trigger box: the event is known from this bar on.
    pub bar: usize,
    /// For basic signals (double, triple, multiple, semi-catapult): against the signal before.
    pub context: Option<Context>,
    /// For basic signals: the slope of the pattern left behind.
    pub triangle: Option<Triangle>,
    /// For basic signals: how many columns back the nearest earlier column of the same kind
    /// still reaches the trigger level ("looking left"); `None` when nothing in the chart does.
    pub resistance_left: Option<usize>,
}

/// What the readers of the chapter may tune; the defaults follow the book.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    /// A pole's column must clear the earlier ones by at least this many boxes (three in the
    /// book's source; the book prefers more than five).
    pub pole_min_boxes: i64,
    /// Opposing poles count as such within this many columns of each other.
    pub opposing_within: usize,
    /// A catapult's first breakout is at most this many boxes beyond the old top.
    pub catapult_max_breakout: i64,
    /// A pattern reversed needs at least this many columns of lower highs and lower lows.
    pub reversed_min_columns: usize,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            pole_min_boxes: 3,
            opposing_within: 4,
            catapult_max_breakout: 3,
            reversed_min_columns: 5,
        }
    }
}

/// The far edge of a column in its direction: the top of an X, the bottom of an O.
const fn edge(c: &Column) -> i64 {
    match c.kind {
        Kind::X => c.hi,
        Kind::O => c.lo,
    }
}

/// Whether `a` is beyond `b` in the direction of `kind` (higher for X, lower for O).
const fn beyond(kind: Kind, a: i64, b: i64) -> bool {
    match kind {
        Kind::X => a > b,
        Kind::O => a < b,
    }
}

/// One step past `level` in the direction of `kind`.
const fn step(kind: Kind, level: i64) -> i64 {
    match kind {
        Kind::X => level + 1,
        Kind::O => level - 1,
    }
}

/// Finds every event of the chapter on `chart`, in the order they became known.
#[must_use]
pub fn find(chart: &Chart, rules: &Rules) -> Vec<Event> {
    let mut events = if chart.reversal >= 2 {
        let mut basic = breakouts(chart);
        let mut more = Vec::new();
        more.extend(catapults(chart, &basic, rules));
        more.extend(traps(&basic));
        more.extend(reversed(chart, &basic, rules));
        more.extend(poles(chart, rules));
        basic.append(&mut more);
        basic
    } else {
        semi_catapults(chart)
    };
    events.sort_by_key(|e| (e.bar, e.column, order(e.pattern)));
    events
}

/// A stable order for events of the same bar and column.
const fn order(p: Pattern) -> u8 {
    match p {
        Pattern::Double => 0,
        Pattern::Triple => 1,
        Pattern::Multiple { .. } => 2,
        Pattern::SemiCatapult { .. } => 3,
        Pattern::Catapult => 4,
        Pattern::PatternReversed { .. } => 5,
        Pattern::Trap => 6,
        Pattern::Broadening => 7,
        Pattern::Pole { .. } => 8,
    }
}

/// The basic signals of a chart with a reversal of two or more boxes: each column that goes
/// beyond the previous column of its kind, with the number of equal tops it breaks.
fn breakouts(chart: &Chart) -> Vec<Event> {
    let cols = &chart.columns;
    let mut out: Vec<Event> = Vec::new();
    for k in 2..cols.len() {
        let (col, prev) = (cols[k], cols[k - 2]);
        if col.kind != prev.kind || !beyond(col.kind, edge(&col), edge(&prev)) {
            continue;
        }
        let level = step(col.kind, edge(&prev));
        // Equal tops (bottoms) going left, two columns at a time.
        let mut tops = 1;
        let mut j = k - 2;
        while j >= 2 && cols[j - 2].kind == col.kind && edge(&cols[j - 2]) == edge(&prev) {
            tops += 1;
            j -= 2;
        }
        let pattern = match tops {
            1 => Pattern::Double,
            2 => Pattern::Triple,
            n => Pattern::Multiple { tops: n },
        };
        let side = Side::of(col.kind);
        let context = Some(match out.last() {
            None => Context::First,
            Some(e) if e.side == side => Context::Continuation,
            Some(_) => Context::Reversal,
        });
        out.push(Event {
            pattern,
            side,
            column: k,
            level,
            bar: chart.fill_bar(k, level),
            context,
            triangle: triangle(cols, k),
            resistance_left: resistance_left(cols, k, level),
        });
    }
    out
}

/// The slope of the pattern before column `k`: the last three bottoms and two tops before an
/// X breakout (three tops and two bottoms before an O breakout).
fn triangle(cols: &[Column], k: usize) -> Option<Triangle> {
    if k < 6 {
        return None;
    }
    let (rising_bottoms, falling_tops) = match cols[k].kind {
        Kind::X => (
            cols[k - 1].lo > cols[k - 3].lo && cols[k - 3].lo > cols[k - 5].lo,
            cols[k - 2].hi < cols[k - 4].hi,
        ),
        Kind::O => (
            cols[k - 2].lo > cols[k - 4].lo,
            cols[k - 1].hi < cols[k - 3].hi && cols[k - 3].hi < cols[k - 5].hi,
        ),
    };
    match (rising_bottoms, falling_tops) {
        (true, true) => Some(Triangle::Symmetrical),
        (true, false) => Some(Triangle::Upside),
        (false, true) => Some(Triangle::Downside),
        (false, false) => None,
    }
}

/// How many columns back the nearest earlier column of the same kind reaches `level`.
fn resistance_left(cols: &[Column], k: usize, level: i64) -> Option<usize> {
    let kind = cols[k].kind;
    (0..k)
        .rev()
        .filter(|&j| cols[j].kind == kind)
        .find(|&j| !beyond(kind, level, edge(&cols[j])))
        .map(|j| k - j)
}

/// The 3-box catapult: a triple or wider breakout of at most `catapult_max_breakout`
/// boxes, a pullback into the pattern without an opposite signal, then a breakout beyond the
/// first breakout column.
fn catapults(chart: &Chart, basic: &[Event], rules: &Rules) -> Vec<Event> {
    let cols = &chart.columns;
    let mut out = Vec::new();
    for first in basic {
        if matches!(first.pattern, Pattern::Double) {
            continue;
        }
        let k = first.column;
        let (Some(pull), Some(second)) = (cols.get(k + 1), cols.get(k + 2)) else { continue };
        let breakout = cols[k];
        // The top (bottom) the first breakout went beyond.
        let old_edge = match breakout.kind {
            Kind::X => first.level - 1,
            Kind::O => first.level + 1,
        };
        let height = (edge(&breakout) - old_edge).abs();
        if height > rules.catapult_max_breakout {
            continue;
        }
        // Back into the pattern, but not beyond the column before the breakout (that would
        // be an opposite signal).
        let into = !beyond(breakout.kind, edge(pull), old_edge);
        let no_opposite = !beyond(pull.kind, edge(pull), edge(&cols[k - 1]));
        if into && no_opposite && beyond(breakout.kind, edge(second), edge(&breakout)) {
            let level = step(breakout.kind, edge(&breakout));
            out.push(Event {
                pattern: Pattern::Catapult,
                side: first.side,
                column: k + 2,
                level,
                bar: chart.fill_bar(k + 2, level),
                context: None,
                triangle: None,
                resistance_left: None,
            });
        }
    }
    out
}

/// Traps: a basic signal followed, as the very next basic signal, by the opposite one within
/// three columns (the next column of the other kind, or the one after a failed pullback);
/// broadening: a trap that is itself trapped.
fn traps(basic: &[Event]) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::new();
    for pair in basic.windows(2) {
        let (first, second) = (pair[0], pair[1]);
        if second.side == first.side || second.column - first.column > 3 {
            continue;
        }
        let pattern = match out.last() {
            Some(t) if t.column == first.column => Pattern::Broadening,
            Some(_) | None => Pattern::Trap,
        };
        out.push(Event {
            pattern,
            side: second.side,
            column: second.column,
            level: second.level,
            bar: second.bar,
            context: None,
            triangle: None,
            resistance_left: None,
        });
    }
    out
}

/// Bearish (bullish) pattern reversed: a buy (sell) that breaks a run of lower highs and lower
/// lows (higher highs and higher lows) of at least `reversed_min_columns` columns.
fn reversed(chart: &Chart, basic: &[Event], rules: &Rules) -> Vec<Event> {
    let cols = &chart.columns;
    let mut out = Vec::new();
    for e in basic {
        let k = e.column;
        // Going left from the column before the breakout, each column of a kind must be
        // against the breakout's direction compared with the one two columns further left.
        let against = |j: usize| -> bool {
            let (a, b) = (cols[j], cols[j - 2]);
            match e.side {
                Side::Buy => edge(&a) < edge(&b),
                Side::Sell => edge(&a) > edge(&b),
            }
        };
        let mut run = 0;
        let mut j = k - 1;
        while j >= 2 && against(j) {
            run += 1;
            j -= 1;
        }
        // `run` columns each lower (higher) than their predecessor of the kind, plus the two
        // columns they are compared with at the left.
        let columns = run + 2;
        if run >= 2 && columns >= rules.reversed_min_columns {
            out.push(Event {
                pattern: Pattern::PatternReversed { columns },
                side: e.side,
                column: k,
                level: e.level,
                bar: e.bar,
                context: None,
                triangle: None,
                resistance_left: None,
            });
        }
    }
    out
}

/// High and low poles: column `k` clears the earlier column of its kind by at least
/// `pole_min_boxes`, and the next column retraces more than half of column `k`.
fn poles(chart: &Chart, rules: &Rules) -> Vec<Event> {
    let cols = &chart.columns;
    let mut out: Vec<Event> = Vec::new();
    for k in 2..cols.len().saturating_sub(1) {
        let (pole, prev, back) = (cols[k], cols[k - 2], cols[k + 1]);
        if pole.kind != prev.kind {
            continue;
        }
        let boxes = match pole.kind {
            Kind::X => pole.hi - prev.hi,
            Kind::O => prev.lo - pole.lo,
        };
        if boxes < rules.pole_min_boxes {
            continue;
        }
        // Half of the pole's column, rounded up (ten Xs: the pole is made at the fifth O).
        let half = (pole.size() + 1) / 2;
        let level = match pole.kind {
            Kind::X => pole.hi - half,
            Kind::O => pole.lo + half,
        };
        let reached = match back.kind {
            Kind::O => back.lo <= level,
            Kind::X => back.hi >= level,
        };
        if !reached {
            continue;
        }
        let side = Side::of(back.kind);
        let opposing = out
            .last()
            .is_some_and(|p: &Event| p.side != side && k + 1 - p.column <= rules.opposing_within);
        out.push(Event {
            pattern: Pattern::Pole { boxes, opposing },
            side,
            column: k + 1,
            level,
            bar: chart.fill_bar(k + 1, level),
            context: None,
            triangle: None,
            resistance_left: None,
        });
    }
    out
}

/// 1-box semi-catapults: a column that goes beyond the highest X (lowest O) of the congestion
/// to its left, back to the column that reaches further. A column may break out of a narrow
/// congestion first and of a wider one later (a weak, then a strong signal); each is an event.
/// A one-step-back column holds a lone mark of the other kind, which is looked at as well.
fn semi_catapults(chart: &Chart) -> Vec<Event> {
    let cols = &chart.columns;
    let mut found: Vec<(Kind, usize, i64, usize)> = Vec::new();
    for (k, col) in cols.iter().enumerate() {
        let mut marks = vec![(col.kind, edge(col))];
        if col.osb {
            marks.push(match col.kind {
                Kind::X => (Kind::O, col.lo),
                Kind::O => (Kind::X, col.hi),
            });
        }
        for (kind, reach) in marks {
            // Toward X: heights as they are; toward O: mirrored, so one walk serves both.
            let up = |level: i64| match kind {
                Kind::X => level,
                Kind::O => -level,
            };
            let mut highest: Option<i64> = None;
            let mut j = k;
            loop {
                let stopper = j.checked_sub(1).map(|i| match kind {
                    Kind::X => up(cols[i].hi),
                    Kind::O => up(cols[i].lo),
                });
                let width = k - j;
                if let Some(m) = highest
                    && stopper.is_none_or(|s| s > m)
                    && width >= 2
                    && up(reach) > m
                {
                    found.push((kind, k, m + 1, width));
                }
                match stopper {
                    Some(s) if highest.is_none_or(|m| s > m) && up(reach) <= s => break,
                    Some(s) => highest = Some(highest.map_or(s, |m| m.max(s))),
                    None => break,
                }
                j -= 1;
            }
        }
    }
    let mut events: Vec<Event> = found
        .into_iter()
        .map(|(kind, k, mirrored, width)| {
            let level = match kind {
                Kind::X => mirrored,
                Kind::O => -mirrored,
            };
            Event {
                pattern: Pattern::SemiCatapult { width },
                side: Side::of(kind),
                column: k,
                level,
                bar: chart.fill_bar(k, level),
                context: None,
                triangle: None,
                resistance_left: resistance_left(cols, k, level),
            }
        })
        .collect();
    events.sort_by_key(|e| (e.bar, e.column, e.level));
    let mut last: Option<Side> = None;
    for e in &mut events {
        e.context = Some(match last {
            None => Context::First,
            Some(s) if s == e.side => Context::Continuation,
            Some(_) => Context::Reversal,
        });
        last = Some(e.side);
    }
    events
}
