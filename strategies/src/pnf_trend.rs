//! `pnf_trend.nrs`: long on a basic buy above the main 45° support line, flat on the first
//! basic sell or at a stop a box under the last O column; 0.5% of equity at risk. A 1% x 3
//! close-only chart, the book's medium horizon. Its DSL port made the same decisions as the
//! Rust strategy it replaced on 1014 symbols of history (plan R3). Not a claim that it pays.

use norsty_sim::scenario::{Arrival, Ran, Scenario};

use crate::Entry;

pub const ENTRY: Entry = Entry {
    name: "pnf_trend",
    description: "Long on a buy above a 45° bullish support line, flat on the first sell or at the stop",
    symbols: &["SPY", "QQQ", "IWM", "NVDA"],
    source: include_str!("../pnf_trend.nrs"),
    scenarios: SCENARIOS,
};

fn long_from(ran: &Ran, column: usize) -> Result<(), String> {
    match ran.decision_columns().first() {
        Some(&(c, t)) if c == column && t > 0.0 => Ok(()),
        other => Err(format!("expected a long at column {column}, got {other:?}")),
    }
}

/// The synthetic P&F cases it must pass (plan L4): run by the test of `strategies/tests` and
/// by Lab's Scenarios tab.
pub const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "a double top after a decline opens a long and holds it through the next buy",
        tokens: "O6 X4 O3 X5 O3 X6",
        arrival: Arrival::Steady,
        expect: |r| {
            long_from(r, 4)?;
            if r.decisions.len() == 1 { Ok(()) } else { Err("a second buy must not trade".into()) }
        },
    },
    Scenario {
        name: "a false breakout: the double bottom right after the buy closes the long",
        tokens: "O6 X4 O3 X5 O6",
        arrival: Arrival::Steady,
        expect: |r| {
            long_from(r, 4)?;
            if r.decision_columns().get(1) == Some(&(5, 0.0)) {
                Ok(())
            } else {
                Err("no exit at the trap".into())
            }
        },
    },
    Scenario {
        name: "a gap through the levels exits at the gap's bar",
        tokens: "O6 X4 O3 X5 O8",
        arrival: Arrival::Gap,
        expect: |r| {
            let exit = r.decisions.get(1).ok_or("no exit")?;
            if exit.target == 0.0 && exit.bar + 1 == r.bars.len() {
                Ok(())
            } else {
                Err(format!("exit {exit:?} of {} bars", r.bars.len()))
            }
        },
    },
    Scenario {
        name: "a top level with the last one is no breakout: no trade",
        tokens: "X5 O3 X3 O3",
        arrival: Arrival::Steady,
        expect: |r| {
            if r.decisions.is_empty() { Ok(()) } else { Err("traded without a signal".into()) }
        },
    },
    Scenario {
        name: "a pole sell is not a basic sell: the long stays",
        tokens: "X4 O3 X5 O3 X6 O4 X7",
        arrival: Arrival::Steady,
        expect: |r| {
            long_from(r, 3)?;
            if r.last_position() > 0.0 { Ok(()) } else { Err("left on a pole".into()) }
        },
    },
];
