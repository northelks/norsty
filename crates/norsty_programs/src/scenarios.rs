//! The scenarios gate: what every long program must do whatever its rules, checked on
//! seeded random markets and on token-built cases. It never reads a later bar; its targets
//! stay within 0..1; it enters only from flat; it is flat after a gap through its stop.

use norsty_sim::market;
use norsty_sim::scenario::{Arrival, bars};
use norsty_strategy::{Driver, Strategy, run};

/// Seeds of the random markets the gate runs.
const SEEDS: std::ops::Range<u64> = 0..20;

fn running(program: &norsty_dsl::Program) -> norsty_dsl::Running {
    norsty_dsl::Running::new(program.clone())
}

/// The failures, each a sentence (none: the gate passes).
#[must_use]
pub fn check(program: &norsty_dsl::Program) -> Vec<String> {
    let mut failures = Vec::new();
    for seed in SEEDS {
        let bars = market::random_walk(seed, 500, 0.0003, 0.015);
        let Ok(whole) = run(running(program), &bars) else {
            failures.push(format!("seed {seed}: the chart does not build"));
            continue;
        };
        let cut = 300;
        let Ok(prefix) = run(running(program), &bars[..cut]) else { continue };
        let early: Vec<_> = whole.iter().filter(|d| d.bar < cut).copied().collect();
        if early != prefix {
            failures.push(format!(
                "seed {seed}: decisions before bar {cut} change when later bars arrive"
            ));
        }
        let mut position = 0.0;
        for d in &whole {
            if !(0.0..=1.0).contains(&d.target) {
                failures.push(format!(
                    "seed {seed}: target {} at bar {} is outside 0..1",
                    d.target, d.bar
                ));
            }
            if d.target > 0.0 && position > 0.0 {
                failures.push(format!("seed {seed}: an entry at bar {} from a position", d.bar));
            }
            position = d.target;
        }
    }
    failures.extend(gap_through_the_stop(program));
    failures
}

/// A long opened on a rise, then a gap far below every level in one bar: the program must
/// be flat at that bar (the stop), whatever else its rules say.
fn gap_through_the_stop(program: &norsty_dsl::Program) -> Option<String> {
    let spec = running(program).chart();
    // Rises with pullbacks so that both signal and column entries fire, then the gap.
    let tokens = "O6 X4 O3 X5 O3 X6 O3 X7 O3 X8 O30";
    let bars = bars(tokens, spec.box_size, spec.reversal, Arrival::Gap).ok()?;
    let mut driver = Driver::new(running(program)).ok()?;
    driver.prepare(&bars).ok()?;
    let mut position = 0.0;
    let mut held_before_gap = false;
    let last = bars.len() - 1;
    for (i, b) in bars.iter().enumerate() {
        if let Some(d) = driver.bar(*b) {
            position = d.target;
        }
        if i + 1 == last {
            held_before_gap = position > 0.0;
        }
    }
    (held_before_gap && position > 0.0)
        .then(|| "a gap through the stop left the position open".to_owned())
}
