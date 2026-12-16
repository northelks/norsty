//! The emulator gate: the program on a fresh emulated Alpaca account (its costs and rules)
//! must agree with its backtest: the same decisions, no order refused, and a final equity
//! within [`TOLERANCE`] of the backtest's. It runs on the first [`RUNS`] symbols of the
//! universe where the program decided at least twice over the agents' last year; a program
//! that made no decision there has nothing to compare and does not pass.

use std::sync::Arc;

use norsty_backtest::emu::{self, SplitActions, Venue};
use norsty_backtest::{Config, Shares};
use serde_json::{Value, json};

use crate::gates::{GATE_SYMBOLS, HELD_OUT_FROM, Market, day};

/// The symbols the emulator runs.
pub const RUNS: usize = 2;

/// The largest relative gap between the emulator's and the backtest's final equity.
pub const TOLERANCE: f64 = 0.02;

/// One run a symbol over the agents' last year.
pub fn check(program: &norsty_dsl::Program, market: &dyn Market) -> Result<Vec<Value>, String> {
    let to = day(HELD_OUT_FROM);
    let from = to - 365 * 86_400;
    let mut out = Vec::new();
    for symbol in market.universe()?.iter().take(GATE_SYMBOLS) {
        if out.len() == RUNS {
            break;
        }
        let Ok(whole) = market.daily(symbol) else { continue };
        let series = whole.window(from, to);
        let input = norsty_backtest::Input {
            bars: &series.bars,
            times: &series.times,
            splits: &series.splits,
        };
        let mut config = Config::default();
        config.shares = Shares::Whole;
        let backtest = norsty_backtest::run(
            crate::relative::running(program, market, &series.times),
            input,
            &config,
        )
        .map_err(|e| e.to_string())?;
        if backtest.decisions.len() < 2 {
            continue;
        }
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let first = series.times.first().copied().unwrap_or(0);
        let clock = norsty_core::clock::SimClock::at(first);
        let ledger =
            norsty_emu::Ledger::open(&dir.path().join("events.db"), Arc::new(clock.clone()))
                .map_err(|e| e.to_string())?;
        let actions = Arc::new(SplitActions::new(symbol, input));
        let symbol = symbol.as_str();
        let mut emulator = norsty_emu::emulator::Emulator::new(ledger, dir.path(), actions);
        let venue =
            Venue { emulator: &mut emulator, clock: &clock, venue: "alpaca_live_emu", symbol };
        let emulated = emu::run(
            crate::relative::running(program, market, &series.times),
            input,
            venue,
            Shares::Whole,
        )
        .map_err(|e| e.to_string())?;
        let refused = emulated.sent.iter().filter(|s| s.outcome.is_err()).count();
        let (a, b) = (
            backtest.equity.last().copied().unwrap_or(0.0),
            emulated.equity.last().copied().unwrap_or(0.0),
        );
        let gap = if a > 0.0 { (a - b).abs() / a } else { 1.0 };
        let same = backtest.decisions == emulated.decisions;
        out.push(json!({
            "symbol": symbol, "decisions": backtest.decisions.len(), "same_decisions": same,
            "refused": refused, "backtest_equity": a, "emulator_equity": b, "gap": gap,
            "agrees": same && refused == 0 && gap <= TOLERANCE,
        }));
    }
    if out.is_empty() {
        out.push(json!({ "agrees": false, "reason": "no symbol of the top 100 had two decisions in the agents' last year: nothing to compare" }));
    }
    Ok(out)
}
