//! Scenarios: synthetic P&F cases as unit tests of a strategy. A scenario is a token string
//! (`X5 O3 X6`), built into bars that make exactly that chart, run through the strategy's
//! driver with the trace on, and checked by its expectation ("long after the breakout").

use norsty_pnf::construction::Bar;
use norsty_strategy::{Decision, Driver, Step, Strategy, Trace};

use crate::market;

/// How the last column arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// A box a bar.
    Steady,
    /// In one bar: a gap through every level (through a stop).
    Gap,
}

/// One case.
#[derive(Debug, Clone, Copy)]
pub struct Scenario {
    pub name: &'static str,
    pub tokens: &'static str,
    pub arrival: Arrival,
    pub expect: fn(&Ran) -> Result<(), String>,
}

/// What the strategy did on a scenario.
#[derive(Debug, Clone, PartialEq)]
pub struct Ran {
    pub bars: Vec<Bar>,
    pub decisions: Vec<Decision>,
    pub trace: Vec<Step>,
}

impl Ran {
    /// The position at the end.
    #[must_use]
    pub fn last_position(&self) -> f64 {
        self.decisions.last().map_or(0.0, |d| d.target)
    }

    /// The column count at each decision (1 is the first column).
    #[must_use]
    pub fn decision_columns(&self) -> Vec<(usize, f64)> {
        self.decisions
            .iter()
            .filter_map(|d| {
                self.trace.iter().find(|s| s.bar == d.bar).map(|s| (s.columns, d.target))
            })
            .collect()
    }
}

/// The bars of a scenario on a strategy's chart (its box in percent, close only).
pub fn bars(
    tokens: &str,
    box_pct: f64,
    reversal: i64,
    arrival: Arrival,
) -> Result<Vec<Bar>, String> {
    let columns = market::parse(tokens)?;
    let mut bars = market::bars(&columns, box_pct, 1);
    if arrival == Arrival::Gap {
        let last = columns.last().map_or(0, |c| usize::try_from(c.1).unwrap_or(0));
        let keep = bars.len().saturating_sub(last);
        let Some(&end) = bars.last() else { return Err("no bars".into()) };
        bars.truncate(keep);
        bars.push(end);
    }
    let built = market::built(&bars, box_pct, reversal);
    if built != columns {
        return Err(format!("the bars build {built:?}, not {tokens}"));
    }
    Ok(bars)
}

/// Runs `strategy` on `scenario`.
pub fn run<S: Strategy>(strategy: S, scenario: &Scenario) -> Result<Ran, String> {
    let spec = strategy.chart();
    let bars = bars(scenario.tokens, spec.box_size, spec.reversal, scenario.arrival)?;
    let mut driver = Driver::new(strategy).map_err(|e| e.to_string())?.traced(Trace::On);
    driver.prepare(&bars).map_err(|e| e.to_string())?;
    let decisions: Vec<Decision> = bars.iter().filter_map(|b| driver.bar(*b)).collect();
    Ok(Ran { bars, decisions, trace: driver.take_trace() })
}

/// Runs every scenario on a fresh strategy; each result by name.
pub fn check<S: Strategy>(
    make: impl Fn() -> S,
    scenarios: &[Scenario],
) -> Vec<(&'static str, Result<(), String>)> {
    scenarios
        .iter()
        .map(|s| {
            (
                s.name,
                run(make(), s).and_then(|ran| {
                    (s.expect)(&ran)
                        .map_err(|e| format!("{e}; decisions {:?}", ran.decision_columns()))
                }),
            )
        })
        .collect()
}
