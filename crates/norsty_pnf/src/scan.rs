//! Dividing a universe into bullish and bearish (book ch. 12).
//!
//! A 3-box log chart is always bullish (last signal a buy) or bearish (last signal a sell),
//! which sorts a universe at once, but too broadly to pick from. The chapter narrows it:
//!
//! 1. the signal is fresh: the column that gave it has gone at most one or two boxes past the
//!    breakout;
//! 2. the 45° trend agrees with the signal;
//! 3. a shorter horizon (half the box) confirms: a column of Xs above the previous one for a
//!    buy, of Os below the previous one for a sell; otherwise the stock waits on a watchlist;
//! 4. relative strength, drawn with the same box, adds weight when its last signal agrees;
//! 5. targets and risk:reward can narrow further.
//!
//! [`classify`] gives each stock its list. All charts must end at the same bar.

use serde::{Deserialize, Serialize};

use crate::construction::Kind;
use crate::patterns::{Pattern, Side};
use crate::reading::{Reading, trend_agrees};

/// What the scan may tune; the defaults follow the chapter.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScanRules {
    /// A signal counts as fresh while its column is at most this many boxes past the
    /// breakout box.
    pub fresh_boxes: i64,
    /// Ask the 45° trend to agree.
    pub with_trend: bool,
}

impl Default for ScanRules {
    fn default() -> Self {
        Self { fresh_boxes: 2, with_trend: true }
    }
}

/// The lists of the chapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum List {
    /// A fresh buy with the trend, confirmed by the short horizon: buy today.
    Buy,
    /// A fresh buy with the trend, the short horizon still correcting: wait for its buy.
    BuyWatch,
    Sell,
    SellWatch,
    /// None of the above.
    Neither,
}

/// One stock's place in the scan.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub list: List,
    /// The medium chart's side (bullish or bearish), however old its signal.
    pub side: Option<Side>,
    /// The side of the relative-strength chart, when one was given.
    pub relative_strength: Option<Side>,
    /// The best reward:risk of an active count the signal's way, with the stop at the first
    /// opposite signal.
    pub reward_to_risk: Option<f64>,
}

/// Whether the last basic signal of a reading is fresh: given in the current column, which
/// has gone at most `boxes` past the breakout box.
fn fresh(reading: &Reading, boxes: i64) -> bool {
    let (Some(signal), Some(current)) = (reading.last_signal, reading.column) else { return false };
    let basic =
        matches!(signal.pattern, Pattern::Double | Pattern::Triple | Pattern::Multiple { .. });
    let past = match signal.side {
        Side::Buy => current.edge - signal.level,
        Side::Sell => signal.level - current.edge,
    };
    basic && signal.column == current.index && past < boxes
}

/// The best reward:risk of an active count the given way, with the stop at the first
/// opposite signal.
fn best_ratio(reading: &Reading, side: Side) -> Option<f64> {
    reading
        .open_counts
        .iter()
        .filter(|c| c.side == side && c.activated.is_some())
        .map(|c| c.reward_to_risk(&reading.scale)[0])
        .max_by(f64::total_cmp)
}

/// Classifies one stock from the reading of its medium chart, the reading of its short
/// chart (half the box) and optionally the reading of its relative-strength chart, all
/// ending at the same bar.
#[must_use]
pub fn classify(
    medium: &Reading,
    short: &Reading,
    relative_strength: Option<&Reading>,
    rules: &ScanRules,
) -> Verdict {
    let side = medium.side();
    let list = match side {
        Some(s)
            if fresh(medium, rules.fresh_boxes)
                && (!rules.with_trend || trend_agrees(medium, s)) =>
        {
            let confirmed = short.column.is_some_and(|c| {
                c.beyond_previous
                    && matches!((s, c.kind), (Side::Buy, Kind::X) | (Side::Sell, Kind::O))
            });
            match (s, confirmed) {
                (Side::Buy, true) => List::Buy,
                (Side::Buy, false) => List::BuyWatch,
                (Side::Sell, true) => List::Sell,
                (Side::Sell, false) => List::SellWatch,
            }
        }
        Some(_) | None => List::Neither,
    };
    Verdict {
        list,
        side,
        relative_strength: relative_strength.and_then(Reading::side),
        reward_to_risk: side.and_then(|s| best_ratio(medium, s)),
    }
}
