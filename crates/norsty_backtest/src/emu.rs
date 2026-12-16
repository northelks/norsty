//! The emulated-live stage (plan P6): the same strategy and driver, with its targets sent
//! as market orders to `norsty_emu`, which applies Alpaca's account rules and costs.
//!
//! Each daily bar is played as two moments on the emulator's clock: the regular open (9:30
//! New York), when the order for the target set at the previous close is sent and filled
//! against the bar's opening quote, and the regular close (16:00), when the strategy sees
//! the closed bar. So the emulator fills nothing the strategy could not have asked for, and
//! the backtest's next-open fill is checked against an independent ledger.

use std::collections::BTreeMap;

use norsty_core::clock::SimClock;
use norsty_emu::Quote;
use norsty_emu::emulator::{Actions, Emulator, OrderIn};
use norsty_strategy::{Decision, Driver, Strategy};
use serde::{Deserialize, Serialize};

use crate::{BacktestError, Input, Shares};

/// The splits of one symbol as the emulator's corporate actions (no dividends).
#[derive(Debug, Clone, PartialEq)]
pub struct SplitActions {
    symbol: String,
    /// `(ex-time epoch seconds, ratio)`, oldest first.
    splits: Vec<(f64, f64)>,
}

impl SplitActions {
    /// From an input's splits: each takes effect at the start of its bar's day.
    #[must_use]
    pub fn new(symbol: &str, input: Input<'_>) -> Self {
        let splits = input
            .splits
            .iter()
            .filter_map(|s| Some((*input.times.get(s.bar)? as f64, s.ratio)))
            .collect();
        Self { symbol: symbol.to_owned(), splits }
    }
}

impl Actions for SplitActions {
    fn splits(&self, symbol: &str) -> Vec<(f64, f64)> {
        if symbol == self.symbol { self.splits.clone() } else { Vec::new() }
    }

    fn dividends(&self, _symbol: &str) -> Vec<(f64, f64)> {
        Vec::new()
    }
}

/// Seconds from a daily bar's time (midnight New York) to the regular open.
const OPEN_S: i64 = 9 * 3600 + 30 * 60;
/// Seconds from a daily bar's time to the regular close.
const CLOSE_S: i64 = 16 * 3600;

/// One order the emulator took or refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sent {
    pub bar: usize,
    /// Positive buys, negative sells.
    pub qty: f64,
    /// The emulator's answer (the order) or its refusal.
    pub outcome: Result<serde_json::Value, String>,
}

/// What a run on the emulator gives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmuReport {
    /// Cash plus the position at each bar's close.
    pub equity: Vec<f64>,
    pub decisions: Vec<Decision>,
    pub sent: Vec<Sent>,
}

/// Where a run trades.
#[derive(Debug)]
pub struct Venue<'a> {
    pub emulator: &'a mut Emulator,
    pub clock: &'a SimClock,
    /// An emulated venue id, such as `alpaca_live_emu`.
    pub venue: &'a str,
    pub symbol: &'a str,
}

/// A quote around a price with a one-cent spread.
fn quote(price: f64, t: i64) -> Quote {
    Quote {
        bid: price - 0.005,
        ask: price + 0.005,
        last: price,
        t_ms: t * 1000,
        ..Default::default()
    }
}

/// Runs a strategy over one symbol's bars as traded on the emulator. The emulator learns the
/// splits from its [`Actions`] (build it with [`SplitActions::new`] from the same input); on
/// a split's bar the strategy's chart is rebuilt on the history adjusted for the splits
/// known by then, as in [`crate::run`].
pub fn run<S: Strategy>(
    strategy: S,
    input: Input<'_>,
    at: Venue<'_>,
    shares: Shares,
) -> Result<EmuReport, BacktestError> {
    if input.bars.len() != input.times.len() {
        return Err(BacktestError::Lengths);
    }
    let mut driver = Driver::new(strategy)?;
    driver.prepare(&input.bars[..crate::next_split(input.splits, 0, input.bars.len())])?;
    let mut pending: Option<f64> = None;
    let mut report = EmuReport { equity: Vec::new(), decisions: Vec::new(), sent: Vec::new() };
    for (i, (bar, &t)) in input.bars.iter().zip(input.times).enumerate() {
        if input.splits.iter().any(|s| s.bar == i && s.ratio > 0.0) {
            driver.rebuild(&crate::adjusted_history(input.bars, input.splits, i))?;
            driver.prepare(&input.bars[i..crate::next_split(input.splits, i, input.bars.len())])?;
        }
        let open = t + OPEN_S;
        at.clock.set(open);
        if let Some(target) = pending.take() {
            let held = at.emulator.position_qty(at.venue, at.symbol);
            let equity = at.emulator.cash(at.venue) + held * bar.open;
            let want = target * equity / bar.open;
            let want = match shares {
                Shares::Whole => want.trunc(),
                Shares::Fractional => want,
            };
            let qty = want - held;
            if qty.abs() > 1e-9 {
                let side = if qty > 0.0 { "buy" } else { "sell" };
                let order = OrderIn::market(at.symbol, side, qty.abs(), "strategy");
                let outcome = at.emulator.submit(at.venue, order).map_err(|e| e.to_string());
                report.sent.push(Sent { bar: i, qty, outcome });
            }
        }
        // The opening quote reaches the emulator a moment after the order (it models latency).
        let seen = open + 1;
        at.clock.set(seen);
        let quotes = BTreeMap::from([(at.symbol.to_owned(), quote(bar.open, seen))]);
        at.emulator
            .tick(&quotes, seen * 1000, None, &[at.venue])
            .map_err(|e| BacktestError::Emulator(e.to_string()))?;
        let close = t + CLOSE_S;
        at.clock.set(close);
        if let Some(decision) = driver.bar(*bar) {
            report.decisions.push(decision);
            pending = Some(decision.target);
        }
        let held = at.emulator.position_qty(at.venue, at.symbol);
        report.equity.push(at.emulator.cash(at.venue) + held * bar.close);
    }
    Ok(report)
}
