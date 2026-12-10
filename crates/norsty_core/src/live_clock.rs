//! The live bar clock (M4.2, runtime step R2): when a live minute bar counts as complete,
//! what a minute without trades gives, and what happens after a reconnect.
//!
//! - A minute's bar is complete when the minute has ended plus a grace period (default
//!   3 s for Alpaca streams): the stream's bar for that minute, if it came, is evaluated
//!   then; a bar that comes later than that is reported as late and not evaluated.
//! - A minute without trades (IEX has many) gives no bar from the stream; it becomes an
//!   empty bar at the same moment, never waited for.
//! - After a disconnect the clock stops evaluating that feed: on the reconnect it reports
//!   the gap, the caller fetches the gap's bars from history and hands them to
//!   [`BarClock::backfill`], and only then does the next live bar count. The journal says
//!   which bars were backfilled.
//!
//! Only minutes inside the session (the caller's `in_session`, the NYSE calendar) count.
//! The clock is pure: time comes in as arguments, so a replay and a test drive it the same
//! way as the live stream.

use std::collections::BTreeMap;

use serde::Serialize;

/// One minute bar; `t` is the minute's start, epoch seconds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MinuteBar {
    pub t: i64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
}

/// What the clock gives.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Tick {
    /// A complete bar, to evaluate. `backfilled`: it came from history after a gap.
    Bar { symbol: String, bar: MinuteBar, backfilled: bool },
    /// A minute in the session with no trades: evaluated as an empty bar (no new prices).
    Empty { symbol: String, t: i64, backfilled: bool },
    /// A bar that came after its minute was already closed as empty: recorded, not evaluated.
    Late { symbol: String, bar: MinuteBar },
    /// The minutes `[from, to)` were missed while disconnected: fetch them and call
    /// [`BarClock::backfill`]; until then nothing of this symbol is evaluated.
    Gap { symbol: String, from: i64, to: i64 },
}

#[derive(Debug, Default)]
struct Sym {
    /// The next minute to close.
    next: i64,
    /// Bars that came and wait for their minute's grace.
    waiting: BTreeMap<i64, MinuteBar>,
    /// A gap waiting for its backfill: `[from, to)`.
    gap: Option<(i64, i64)>,
}

type InSession = Box<dyn Fn(i64) -> bool + Send + Sync>;

/// The clock of one feed.
pub struct BarClock {
    grace_ms: i64,
    in_session: InSession,
    syms: BTreeMap<String, Sym>,
    /// When the feed dropped, epoch ms.
    down_since: Option<i64>,
}

impl std::fmt::Debug for BarClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BarClock")
            .field("grace_ms", &self.grace_ms)
            .field("symbols", &self.syms.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

fn minute(ms: i64) -> i64 {
    (ms.div_euclid(1000)).div_euclid(60) * 60
}

impl BarClock {
    pub fn new(grace_ms: i64, in_session: impl Fn(i64) -> bool + Send + Sync + 'static) -> Self {
        Self { grace_ms, in_session: Box::new(in_session), syms: BTreeMap::new(), down_since: None }
    }

    /// Starts following a symbol at `now_ms`: the current minute is the first it closes
    /// (no earlier minute is invented).
    pub fn follow(&mut self, symbol: &str, now_ms: i64) {
        self.syms
            .entry(symbol.to_string())
            .or_insert_with(|| Sym { next: minute(now_ms), ..Default::default() });
    }

    pub fn symbols(&self) -> Vec<String> {
        self.syms.keys().cloned().collect()
    }

    /// A bar from the stream.
    pub fn on_bar(&mut self, symbol: &str, bar: MinuteBar) -> Option<Tick> {
        let s = self.syms.get_mut(symbol)?;
        if bar.t < s.next {
            // Its minute is closed already (as empty, or it is a repeat).
            return Some(Tick::Late { symbol: symbol.into(), bar });
        }
        s.waiting.insert(bar.t, bar);
        None
    }

    /// Closes every minute whose grace has passed, in time order per symbol.
    pub fn tick(&mut self, now_ms: i64) -> Vec<Tick> {
        let mut out = Vec::new();
        if self.down_since.is_some() {
            return out;
        }
        for (name, s) in &mut self.syms {
            if s.gap.is_some() {
                continue;
            }
            while (s.next + 60) * 1000 + self.grace_ms <= now_ms {
                let m = s.next;
                s.next += 60;
                match s.waiting.remove(&m) {
                    Some(bar) => {
                        out.push(Tick::Bar { symbol: name.clone(), bar, backfilled: false })
                    }
                    None if (self.in_session)(m) => {
                        out.push(Tick::Empty { symbol: name.clone(), t: m, backfilled: false });
                    }
                    None => {}
                }
            }
        }
        out
    }

    /// The feed dropped at `now_ms`.
    pub fn disconnected(&mut self, now_ms: i64) {
        self.down_since.get_or_insert(now_ms);
    }

    /// The feed is back at `now_ms`: one gap per symbol for the minutes that closed while
    /// it was down (bars that came before the drop are kept and used by the backfill).
    pub fn reconnected(&mut self, now_ms: i64) -> Vec<Tick> {
        if self.down_since.take().is_none() {
            return Vec::new();
        }
        let mut out = Vec::new();
        // The last minute whose grace has passed, exclusive end.
        let to = minute(now_ms - self.grace_ms);
        for (name, s) in &mut self.syms {
            let from = s.gap.map_or(s.next, |g| g.0);
            if to > from {
                s.gap = Some((from, to));
                out.push(Tick::Gap { symbol: name.clone(), from, to });
            }
        }
        out
    }

    /// The gap's bars from history: closes the gap's minutes in order (bars the stream gave
    /// before the drop count too), then live bars count again.
    pub fn backfill(&mut self, symbol: &str, bars: Vec<MinuteBar>) -> Vec<Tick> {
        let mut out = Vec::new();
        let Some(s) = self.syms.get_mut(symbol) else { return out };
        let Some((from, to)) = s.gap.take() else { return out };
        for b in bars.into_iter().filter(|b| b.t >= from && b.t < to) {
            s.waiting.entry(b.t).or_insert(b);
        }
        let mut m = from;
        while m < to {
            match s.waiting.remove(&m) {
                Some(bar) => out.push(Tick::Bar { symbol: symbol.into(), bar, backfilled: true }),
                None if (self.in_session)(m) => {
                    out.push(Tick::Empty { symbol: symbol.into(), t: m, backfilled: true });
                }
                None => {}
            }
            m += 60;
        }
        s.next = to;
        out
    }

    /// The open gaps (a failed backfill is retried with these).
    pub fn gaps(&self) -> Vec<(String, i64, i64)> {
        self.syms.iter().filter_map(|(k, s)| s.gap.map(|(a, b)| (k.clone(), a, b))).collect()
    }
}
