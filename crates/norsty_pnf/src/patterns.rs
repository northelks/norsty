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

impl Event {
    /// A minor signal inside a bigger pattern (ch. 3, when to ignore a signal): looking left,
    /// an earlier column of its kind still reaches its level, so the level is still defended.
    /// The signal that clears everything to its left is the one to take.
    #[must_use]
    pub const fn is_minor(&self) -> bool {
        self.resistance_left.is_some()
    }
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

/// How far left [`control`] looks for the fight over a level when no earlier column of the
/// breakout's kind had reached it.
pub const CONTROL_LOOKBACK: usize = 20;

/// How a breakout's level was fought over before it broke (ch. 3, control and its
/// reassertion): the more often one side was forced back at the level, the more the
/// breakout means. Read from the columns and signals before the breakout only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Control {
    /// Earlier columns of the breakout's kind that stopped one box short of the trigger:
    /// the times the level held (two for a triple top).
    pub held: usize,
    /// Columns of the breakout's kind that turned back further short: the other side in
    /// control for a while.
    pub fell_short: usize,
    /// The other side gave a basic signal inside the pattern before this breakout: control
    /// taken, then won back.
    pub reasserted: bool,
    /// Columns the fight took: from the last earlier column of the breakout's kind that had
    /// reached the level (at most [`CONTROL_LOOKBACK`]) to the breakout's column.
    pub width: usize,
}

/// The kind of the marks a signal of `side` is made of: on a 1-box chart the breakout may be
/// the lone mark of a one-step-back column of the other kind.
const fn side_kind(side: Side) -> Kind {
    match side {
        Side::Buy => Kind::X,
        Side::Sell => Kind::O,
    }
}

/// The first column of the fight over `event`'s level: after the last earlier column of its
/// kind that had reached the level, at most [`CONTROL_LOOKBACK`] back.
fn fight_start(chart: &Chart, event: &Event) -> usize {
    let kind = side_kind(event.side);
    let earliest = event.column.saturating_sub(CONTROL_LOOKBACK);
    (earliest..event.column)
        .rev()
        .find(|&j| {
            let column = &chart.columns[j];
            column.kind == kind && !beyond(kind, event.level, edge(column))
        })
        .map_or(earliest, |j| j + 1)
}

/// Where the activity of a congestion sits (ch. 3, congestion analysis): many marks low in
/// the range are buyers taking every dip (accumulation), many high are sellers taking every
/// rise (distribution).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lean {
    Accumulation,
    Distribution,
    Neither,
}

/// A congestion: columns `first..=last`, their range, the marks on each row and where most of
/// them sit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Congestion {
    pub first: usize,
    pub last: usize,
    pub lo: i64,
    pub hi: i64,
    /// Marks (Xs and Os) on each level of the range.
    pub rows: std::collections::BTreeMap<i64, usize>,
    /// The level with most marks, the lowest of equals.
    pub busiest: i64,
    /// The mean level of the marks, as a share of the range from its low (0) to its high (1).
    pub centre: f64,
    /// Accumulation when the centre is in the lower third, distribution in the upper third.
    pub lean: Lean,
}

/// The congestion of columns `first..=last` (a range the caller found).
#[must_use]
pub fn congestion(chart: &Chart, first: usize, last: usize) -> Congestion {
    let columns = &chart.columns[first..=last];
    let lo = columns.iter().map(|c| c.lo).min().unwrap_or(0);
    let hi = columns.iter().map(|c| c.hi).max().unwrap_or(0);
    let mut rows = std::collections::BTreeMap::new();
    for column in columns {
        for level in column.lo..=column.hi {
            *rows.entry(level).or_insert(0usize) += 1;
        }
    }
    let busiest = rows.iter().max_by_key(|(level, n)| (**n, -**level)).map_or(lo, |(l, _)| *l);
    let marks: usize = rows.values().sum();
    let weighted: f64 = rows.iter().map(|(level, n)| (*level - lo) as f64 * *n as f64).sum();
    let centre =
        if hi > lo && marks > 0 { weighted / marks as f64 / (hi - lo) as f64 } else { 0.5 };
    let lean = if centre < 1.0 / 3.0 {
        Lean::Accumulation
    } else if centre > 2.0 / 3.0 {
        Lean::Distribution
    } else {
        Lean::Neither
    };
    Congestion { first, last, lo, hi, rows, busiest, centre, lean }
}

/// The congestion a basic signal broke out of: the columns of the fight over its level
/// ([`control`]) but the first, which is the move into it from the last column that had
/// reached the level; `None` when nothing is left.
#[must_use]
pub fn congestion_before(chart: &Chart, event: &Event) -> Option<Congestion> {
    let first = fight_start(chart, event) + 1;
    (event.column > first).then(|| congestion(chart, first, event.column - 1))
}

/// Double, triple and multiple tops and bottoms and semi-catapults: the signals everything
/// else is read around.
#[must_use]
pub const fn is_basic(pattern: Pattern) -> bool {
    matches!(
        pattern,
        Pattern::Double | Pattern::Triple | Pattern::Multiple { .. } | Pattern::SemiCatapult { .. }
    )
}

/// The fewest columns a fulcrum's congestion holds: the chapter asks for substantial
/// sideways activity.
pub const FULCRUM_MIN_COLUMNS: usize = 6;

/// A fulcrum (ch. 3): a reversal out of a long congestion. A fulcrum bottom is a move down
/// into a congestion of short columns whose lows are tested again, broken out of by a buy
/// above the congestion's high (the full catapult); a top is its mirror. Our rules for the
/// chapter's judgement: at least [`FULCRUM_MIN_COLUMNS`] columns; the move in at least twice
/// the congestion's mean column; two or more columns back to within a box of the low (the
/// high for a top); activity not leaning the wrong way.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fulcrum {
    /// The breakout that completed it.
    pub catapult: Event,
    pub congestion: Congestion,
    /// The bar of the next signal its way, before any against it: the reversal goes on.
    pub confirmed: Option<usize>,
    /// The bar of a signal the other way beyond the congestion's far end (its low for a
    /// bottom): the fulcrum failed.
    pub failed: Option<usize>,
}

/// The fulcrums of `chart`, bottoms and tops, in the order their catapults came.
#[must_use]
pub fn fulcrums(chart: &Chart, events: &[Event]) -> Vec<Fulcrum> {
    let mut out = Vec::new();
    for event in events.iter().filter(|e| is_basic(e.pattern)) {
        let Some(congestion) = congestion_before(chart, event) else { continue };
        // A later breakout out of the same base (in its catapult's column or past it) is
        // that fulcrum's follow-through, not another.
        let same_base =
            |f: &Fulcrum| f.catapult.side == event.side && congestion.first <= f.catapult.column;
        if out.iter().any(same_base) {
            continue;
        }
        let kind = side_kind(event.side);
        let columns = &chart.columns[congestion.first..=congestion.last];
        if columns.len() < FULCRUM_MIN_COLUMNS {
            continue;
        }
        let mean = columns.iter().map(|c| c.size() as f64).sum::<f64>() / columns.len() as f64;
        let move_in = chart.columns[congestion.first - 1].size() as f64;
        let (floor, wrong_lean) = match event.side {
            Side::Buy => (congestion.lo, Lean::Distribution),
            Side::Sell => (congestion.hi, Lean::Accumulation),
        };
        let tests =
            columns.iter().filter(|c| c.kind != kind && (edge(c) - floor).abs() <= 1).count();
        let clears = beyond(
            kind,
            event.level,
            match event.side {
                Side::Buy => congestion.hi,
                Side::Sell => congestion.lo,
            },
        );
        if move_in < 2.0 * mean || tests < 2 || congestion.lean == wrong_lean || !clears {
            continue;
        }
        let later = events.iter().filter(|e| e.bar > event.bar && is_basic(e.pattern));
        let mut confirmed = None;
        let mut failed = None;
        let mut against = false;
        for e in later {
            if e.side == event.side {
                if !against && confirmed.is_none() {
                    confirmed = Some(e.bar);
                }
            } else {
                against = true;
                if failed.is_none() && beyond(side_kind(e.side), e.level, floor) {
                    failed = Some(e.bar);
                }
            }
        }
        out.push(Fulcrum { catapult: *event, congestion, confirmed, failed });
    }
    out
}

/// A trap as a trade (ch. 3): its first signal is taken, as every signal is, and the
/// opposite signal that springs the trap closes it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrapTrade {
    /// The signal the trap caught.
    pub trapped: Event,
    /// The opposite signal that closed it (the trap's own event).
    pub closed_by: Event,
    /// Boxes lost: the depth of the pattern between the two signals' trigger levels.
    pub lost_boxes: i64,
}

/// The trades of the chart's traps and broadening patterns, in the order they closed.
#[must_use]
pub fn trap_trades(events: &[Event]) -> Vec<TrapTrade> {
    events
        .iter()
        .filter(|e| matches!(e.pattern, Pattern::Trap | Pattern::Broadening))
        .filter_map(|closed_by| {
            let trapped = events.iter().rfind(|e| {
                is_basic(e.pattern) && e.side != closed_by.side && e.bar <= closed_by.bar
            })?;
            Some(TrapTrade {
                trapped: *trapped,
                closed_by: *closed_by,
                lost_boxes: (trapped.level - closed_by.level).abs(),
            })
        })
        .collect()
}

/// A pole's early action as a trade (ch. 3): taken when the column back passes half of the
/// pole (the pole's event), at risk of one reversal against it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PoleTrade {
    pub pole: Event,
    /// The level taken at: the pole's event.
    pub entry: i64,
    /// One reversal back from the entry: the column back turning there cancels the pole.
    pub stop: i64,
    /// The bar of a basic signal the pole's way in the column back: the pole completed.
    pub confirmed: Option<usize>,
    /// The bar the column back gave way to the next column without that signal.
    pub cancelled: Option<usize>,
}

/// The early-action trades of the chart's poles.
#[must_use]
pub fn pole_trades(chart: &Chart, events: &[Event]) -> Vec<PoleTrade> {
    events
        .iter()
        .filter(|e| matches!(e.pattern, Pattern::Pole { .. }))
        .map(|pole| {
            let stop = match pole.side {
                Side::Sell => pole.level + chart.reversal,
                Side::Buy => pole.level - chart.reversal,
            };
            let confirmed = events
                .iter()
                .find(|e| {
                    is_basic(e.pattern)
                        && e.side == pole.side
                        && e.column == pole.column
                        && e.bar >= pole.bar
                })
                .map(|e| e.bar);
            let cancelled = confirmed
                .is_none()
                .then(|| chart.columns.get(pole.column + 1).map(|next| next.i0))
                .flatten();
            PoleTrade { pole: *pole, entry: pole.level, stop, confirmed, cancelled }
        })
        .collect()
}

/// The fight over the level of `event`, a basic signal, before it broke; `events` are the
/// chart's events.
#[must_use]
pub fn control(chart: &Chart, events: &[Event], event: &Event) -> Control {
    let kind = side_kind(event.side);
    let level = event.level;
    let start = fight_start(chart, event);
    let fought = &chart.columns[start..event.column];
    let short_by = |column: &Column| match kind {
        Kind::X => level - column.hi,
        Kind::O => column.lo - level,
    };
    let same: Vec<i64> = fought.iter().filter(|c| c.kind == kind).map(short_by).collect();
    let reasserted = events.iter().any(|e| {
        e.side != event.side
            && e.bar < event.bar
            && (start..event.column).contains(&e.column)
            && is_basic(e.pattern)
    });
    Control {
        held: same.iter().filter(|&&by| by == 1).count(),
        fell_short: same.iter().filter(|&&by| by > 1).count(),
        reasserted,
        width: event.column - start,
    }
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
    // Within a bar, in the order the column filled its boxes: up for X, down for O.
    events.sort_by_key(|e| {
        let col = cols[e.column];
        let filled = match e.side {
            Side::Buy => e.level - col.lo,
            Side::Sell => col.hi - e.level,
        };
        (e.bar, e.column, filled)
    });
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
