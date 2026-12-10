//! Experiments on a strategy: knock a block out and see what changes; make one column a box
//! longer or shorter and count how many decisions change (a strategy whose decisions flip
//! on one box is fitted to noise).

use norsty_pnf::construction::Bar;
use norsty_strategy::{Decision, Strategy, run};
use serde::Serialize;

use crate::market::{self, Column};

/// The gross return of following `decisions` on close-only `bars` (the target set at a
/// bar's close holds over the next bar).
#[must_use]
pub fn gross(decisions: &[Decision], bars: &[Bar]) -> f64 {
    let mut position = 0.0;
    let mut next = decisions.iter().peekable();
    let mut equity = 1.0;
    for i in 0..bars.len() {
        if i > 0 && bars[i - 1].close > 0.0 {
            equity *= 1.0 + position * (bars[i].close / bars[i - 1].close - 1.0);
        }
        while let Some(d) = next.next_if(|d| d.bar == i) {
            position = d.target;
        }
    }
    equity - 1.0
}

/// The targets in order (what a decision-level comparison looks at).
fn targets(decisions: &[Decision]) -> Vec<f64> {
    decisions.iter().map(|d| d.target).collect()
}

/// How far two decision sequences part: the length difference plus the targets that differ.
#[must_use]
pub fn changed(a: &[Decision], b: &[Decision]) -> usize {
    let (ta, tb) = (targets(a), targets(b));
    let differ = ta.iter().zip(&tb).filter(|(x, y)| (*x - *y).abs() > 1e-12).count();
    differ + ta.len().abs_diff(tb.len())
}

/// One block knocked out.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Knockout {
    pub block: String,
    pub decisions: usize,
    pub changed: usize,
    pub gross: f64,
}

/// The strategy whole (`make(None)`), then without each of `blocks` in turn
/// (`make(Some(block))`).
pub fn knockouts<S: Strategy>(
    make: impl Fn(Option<&str>) -> S,
    blocks: &[String],
    bars: &[Bar],
) -> Result<(f64, Vec<Knockout>), String> {
    let base = run(make(None), bars).map_err(|e| e.to_string())?;
    let whole = gross(&base, bars);
    let mut out = Vec::new();
    for block in blocks {
        let without = run(make(Some(block)), bars).map_err(|e| e.to_string())?;
        out.push(Knockout {
            block: block.clone(),
            decisions: without.len(),
            changed: changed(&base, &without),
            gross: gross(&without, bars),
        });
    }
    Ok((whole, out))
}

/// The perturbation test's result.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Perturbation {
    pub columns: usize,
    pub decisions: usize,
    /// Perturbed charts tried (each column a box longer and a box shorter).
    pub tried: usize,
    /// Of them, the ones where any decision changed.
    pub flipped: usize,
    /// Decisions changed, summed over every perturbed chart.
    pub changed: usize,
}

impl Perturbation {
    /// The share of one-box perturbations that change a decision.
    #[must_use]
    pub fn fragility(&self) -> f64 {
        if self.tried == 0 { 0.0 } else { self.flipped as f64 / self.tried as f64 }
    }
}

/// Every column of `columns` a box longer and a box shorter, the strategy run on each.
pub fn perturbation<S: Strategy>(
    make: impl Fn() -> S,
    columns: &[Column],
) -> Result<Perturbation, String> {
    let spec = make().chart();
    let base_bars = market::bars(columns, spec.box_size, 1);
    let base = run(make(), &base_bars).map_err(|e| e.to_string())?;
    let mut result = Perturbation {
        columns: columns.len(),
        decisions: base.len(),
        tried: 0,
        flipped: 0,
        changed: 0,
    };
    for index in 0..columns.len() {
        for delta in [-1, 1] {
            let moved = market::perturb(columns, index, delta, spec.reversal);
            if moved == columns {
                continue;
            }
            let bars = market::bars(&moved, spec.box_size, 1);
            let decisions = run(make(), &bars).map_err(|e| e.to_string())?;
            let n = changed(&base, &decisions);
            result.tried += 1;
            result.flipped += usize::from(n > 0);
            result.changed += n;
        }
    }
    Ok(result)
}
