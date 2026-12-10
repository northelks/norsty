//! The strategies: DSL programs (`strategies/*.nrs`, plan R3), each registered here with its
//! scenarios. The CLI and the Terminal know them from [`all`]. Programs are written by
//! agents in the DSL (plan R5) and checked by the gates (plan R4); the ones here are the
//! examples and the programs that passed.

use norsty_dsl::ast::BoxSize;
use norsty_strategy::Strategy;

pub mod pnf_trend;

/// What a run may set on a strategy.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Params {
    /// The box in percent, in place of the program's own.
    pub box_pct: Option<f64>,
}

/// A registered strategy.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub name: &'static str,
    pub description: &'static str,
    /// The symbols Lab runs it on by default.
    pub symbols: &'static [&'static str],
    /// The program's text.
    pub source: &'static str,
    /// The synthetic P&F cases it must pass (Lab's Scenarios tab, its test).
    pub scenarios: &'static [norsty_sim::scenario::Scenario],
}

impl Entry {
    /// The program checked, with the run's parameters.
    pub fn program(&self, params: &Params) -> Result<norsty_dsl::Program, String> {
        let mut program = norsty_dsl::parse(self.source)
            .map_err(|e| format!("{}: {}", self.name, norsty_dsl::render(self.source, &e)))?;
        if let Some(b) = params.box_pct {
            program.chart.box_size = BoxSize::Percent(b);
        }
        Ok(program)
    }

    /// The program ready for a driver.
    pub fn make(&self, params: &Params) -> Result<Box<dyn Strategy>, String> {
        Ok(Box::new(norsty_dsl::Running::new(self.program(params)?)))
    }
}

const ALL: &[Entry] = &[pnf_trend::ENTRY];

/// Every strategy, in the order of the list.
#[must_use]
pub fn all() -> &'static [Entry] {
    ALL
}

/// A strategy by name (`pnf_trend` and `pnf-trend` are one).
#[must_use]
pub fn find(name: &str) -> Option<&'static Entry> {
    let name = name.replace('-', "_");
    ALL.iter().find(|e| e.name == name)
}
