//! A seeded world: bars by symbol that close at set times, and windows in which the stream
//! is down. Its moments come from the runtime's fast clock (tokio's paused clock), so a
//! sleep of a day takes no time and the same run always sees the same moments.

use std::collections::BTreeMap;

use norsty_core::bars::Bars;
use norsty_pnf::construction::Bar;
use norsty_runtime::world::World;

/// Bars that close every `step_ms` from `start_ms` (each stamped with its close, seconds).
#[must_use]
pub fn feed(bars: &[Bar], start_ms: i64, step_ms: i64) -> Bars {
    let mut out = Bars::with_capacity(bars.len());
    for (i, b) in bars.iter().enumerate() {
        let close_ms = start_ms + (i as i64 + 1) * step_ms;
        out.push(close_ms / 1000, b.open, b.high, b.low, b.close, 1000.0);
    }
    out
}

/// The world of a simulation.
#[derive(Debug)]
pub struct SimWorld {
    feeds: BTreeMap<String, Bars>,
    /// Windows (ms) in which the stream is down.
    gaps: Vec<(i64, i64)>,
}

impl SimWorld {
    #[must_use]
    pub fn new(feeds: BTreeMap<String, Bars>, gaps: Vec<(i64, i64)>) -> Self {
        Self { feeds, gaps }
    }
}

impl World for SimWorld {
    fn bars(&self, symbol: &str, _tf: &str, as_of_ms: i64) -> Result<Bars, String> {
        if self.gaps.iter().any(|(from, to)| (*from..*to).contains(&as_of_ms)) {
            return Err(format!("the stream of {symbol} is down"));
        }
        let all = self.feeds.get(symbol).ok_or_else(|| format!("no feed for {symbol}"))?;
        let n = all.t.partition_point(|t| t * 1000 <= as_of_ms);
        Ok(all.prefix(n))
    }
}
