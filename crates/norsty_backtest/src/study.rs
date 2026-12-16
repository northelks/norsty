//! The book's event study (plan P4, idea 1): what followed each chapter-3 pattern and each
//! chapter-5 count on a chart.
//!
//! For every event the study takes the close of the bar that made it known and looks
//! `horizon` bars ahead: the return in the event's direction, net of a round-trip cost, and
//! the worst move against it on the way (adverse excursion). For counts it records whether the
//! target was met and in how many bars from activation. Results are grouped by pattern and
//! side; pooling them across a universe and through the trial ledger is the caller's.
//!
//! Every figure starts at the bar the event became known, so the study measures what a reader
//! could have acted on.

use std::collections::BTreeMap;

use norsty_pnf::counts::{Count, Measure};
use norsty_pnf::patterns::{Event, Side};
use serde::{Deserialize, Serialize};

/// What is grouped together.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Key {
    /// The pattern's name without its numbers (`Multiple`, `Pole`, ...).
    pub pattern: String,
    pub side: String,
}

/// The outcome of one event.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    pub bar: usize,
    /// The return in the event's direction after `horizon` bars, net of costs.
    pub ret: f64,
    /// The worst move against the event within the horizon (zero or negative).
    pub adverse: f64,
}

/// The figures of one group.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub n: usize,
    pub mean: f64,
    pub median: f64,
    /// The share of events with a positive net return.
    pub hit_rate: f64,
    pub mean_adverse: f64,
}

fn name(event: &Event) -> String {
    let debug = format!("{:?}", event.pattern);
    debug.split([' ', '{']).next().unwrap_or_default().to_owned()
}

const fn sign(side: Side) -> f64 {
    match side {
        Side::Buy => 1.0,
        Side::Sell => -1.0,
    }
}

/// The outcome of every event that has `horizon` bars after it, grouped.
#[must_use]
pub fn events(
    events: &[Event],
    close: &[f64],
    horizon: usize,
    round_trip_bps: f64,
) -> BTreeMap<Key, Vec<Outcome>> {
    let cost = round_trip_bps / 10_000.0;
    let mut out: BTreeMap<Key, Vec<Outcome>> = BTreeMap::new();
    for e in events {
        let end = e.bar + horizon;
        let (Some(&start), Some(&finish)) = (close.get(e.bar), close.get(end)) else { continue };
        if !(start > 0.0) {
            continue;
        }
        let s = sign(e.side);
        let ret = s * (finish / start - 1.0) - cost;
        let adverse =
            close[e.bar..=end].iter().map(|p| (s * (p / start - 1.0)).min(0.0)).fold(0.0, f64::min);
        let key = Key { pattern: name(e), side: format!("{:?}", e.side) };
        out.entry(key).or_default().push(Outcome { bar: e.bar, ret, adverse });
    }
    out
}

/// The summary of a group.
#[must_use]
pub fn summarise(outcomes: &[Outcome]) -> Summary {
    let n = outcomes.len();
    if n == 0 {
        return Summary { n, mean: 0.0, median: 0.0, hit_rate: 0.0, mean_adverse: 0.0 };
    }
    let mut rets: Vec<f64> = outcomes.iter().map(|o| o.ret).collect();
    rets.sort_by(f64::total_cmp);
    let median = if n % 2 == 1 { rets[n / 2] } else { (rets[n / 2 - 1] + rets[n / 2]) / 2.0 };
    Summary {
        n,
        mean: rets.iter().sum::<f64>() / n as f64,
        median,
        hit_rate: rets.iter().filter(|r| **r > 0.0).count() as f64 / n as f64,
        mean_adverse: outcomes.iter().map(|o| o.adverse).sum::<f64>() / n as f64,
    }
}

/// How counts of one kind fared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct CountSummary {
    pub activated: usize,
    pub achieved: usize,
    pub negated: usize,
    /// The share of activated counts that met their target.
    pub achieved_share: f64,
    /// The mean number of bars from activation to the target, over met counts.
    pub mean_bars_to_target: f64,
}

/// Counts grouped by how they were measured (vertical, horizontal, 1-box row).
#[must_use]
pub fn counts(counts: &[Count]) -> BTreeMap<String, CountSummary> {
    let mut groups: BTreeMap<String, Vec<&Count>> = BTreeMap::new();
    for c in counts {
        let kind = match c.measure {
            Measure::Vertical { .. } => "vertical",
            Measure::Horizontal { .. } => "horizontal",
            Measure::Row { .. } => "row",
            Measure::RowTimesReversal { .. } => "row x reversal",
        };
        groups.entry(kind.to_owned()).or_default().push(c);
    }
    groups
        .into_iter()
        .map(|(kind, cs)| {
            let activated: Vec<&&Count> = cs.iter().filter(|c| c.activated.is_some()).collect();
            let met: Vec<usize> =
                activated.iter().filter_map(|c| c.achieved?.checked_sub(c.activated?)).collect();
            let negated = activated.iter().filter(|c| c.negated.is_some()).count();
            let summary = CountSummary {
                activated: activated.len(),
                achieved: met.len(),
                negated,
                achieved_share: if activated.is_empty() {
                    0.0
                } else {
                    met.len() as f64 / activated.len() as f64
                },
                mean_bars_to_target: if met.is_empty() {
                    0.0
                } else {
                    met.iter().sum::<usize>() as f64 / met.len() as f64
                },
            };
            (kind, summary)
        })
        .collect()
}
