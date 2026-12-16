//! The gates a program passes on its way to paper (plan R4), in order: the checker, the
//! scenarios, the simulation on the agents' period, the held-out check, the emulator, shadow
//! and paper. A version that fails a gate stays there; a change is a new version and starts
//! again. The numbers were fixed with the user before any code (plan stage R):
//!
//! - The agents' period is 2016-2023; the held-out period runs from 2024-01-01 to today.
//!   A family (a program's name, every version) gets at most [`HELD_OUT_TRIES`] held-out
//!   checks, and an agent learns only passed or failed from them.
//! - A simulation passes with at least [`MIN_TRADES`] trades over the gate's symbols, a
//!   Sharpe above what the best of the family's tries would show by luck (the deflated
//!   Sharpe, here as SR − SR₀ > 0), and a drawdown no worse than buy-and-hold SPY.
//! - Shadow lasts at least [`SHADOW_DAYS`] trading days and [`SHADOW_DECISIONS`] decisions.
//!
//! Every simulation and held-out check is a trial of the family in the ledger.

use std::collections::BTreeMap;
use std::path::PathBuf;

use norsty_backtest::ledger::{self, Near, Trial};
use norsty_backtest::{Config, Input, Report};
use norsty_pnf::Bar;
use norsty_pnf::adjust::Split;
use serde::Serialize;
use serde_json::{Value, json};

use crate::store::{GateRow, Store, StoreError, Stored};

/// The first day of the agents' period (New York).
pub const AGENTS_FROM: (i16, i8, i8) = (2016, 1, 1);
/// The first day of the held-out period; the agents' period ends the day before.
pub const HELD_OUT_FROM: (i16, i8, i8) = (2024, 1, 1);
pub const HELD_OUT_TRIES: u32 = 5;
pub const MIN_TRADES: usize = 30;
/// The held-out period is two years against the agents' eight: fewer trades suffice.
pub const MIN_HELD_OUT_TRADES: usize = 10;
pub const SHADOW_DAYS: usize = 20;
pub const SHADOW_DECISIONS: usize = 5;
/// The symbols a simulation runs on: the first of the universe (the top by dollar volume).
pub const GATE_SYMBOLS: usize = 100;
/// How close by its rules an earlier program of another name must be to be noted as the
/// same idea (`norsty_dsl::identity::distance`, a share of the parts not in common).
pub const NEAR: f64 = 0.25;

/// A gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Gate {
    Checker,
    Scenarios,
    Simulation,
    HeldOut,
    Emulator,
    Shadow,
    Paper,
}

impl Gate {
    pub const ORDER: [Self; 7] = [
        Self::Checker,
        Self::Scenarios,
        Self::Simulation,
        Self::HeldOut,
        Self::Emulator,
        Self::Shadow,
        Self::Paper,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Checker => "checker",
            Self::Scenarios => "scenarios",
            Self::Simulation => "simulation",
            Self::HeldOut => "held-out",
            Self::Emulator => "emulator",
            Self::Shadow => "shadow",
            Self::Paper => "paper",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ORDER.into_iter().find(|g| g.name() == text)
    }
}

/// How a gate went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Passed,
    Failed,
    /// Waiting on time (shadow) or on the user (paper).
    Pending,
}

impl Outcome {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Pending => "pending",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Passed, Self::Failed, Self::Pending].into_iter().find(|o| o.name() == text)
    }
}

/// A symbol's daily bars as traded, with their times and splits as known.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub bars: Vec<Bar>,
    pub times: Vec<i64>,
    pub splits: Vec<Split>,
}

impl Series {
    /// The bars with `from <= t < to` (epoch seconds), splits re-counted from the cut.
    #[must_use]
    pub fn window(&self, from: i64, to: i64) -> Self {
        let start = self.times.partition_point(|t| *t < from);
        let end = self.times.partition_point(|t| *t < to);
        Self {
            bars: self.bars[start..end].to_vec(),
            times: self.times[start..end].to_vec(),
            splits: self
                .splits
                .iter()
                .filter(|s| s.bar > start && s.bar < end)
                .map(|s| Split { bar: s.bar - start, ratio: s.ratio })
                .collect(),
        }
    }

    fn input(&self) -> Input<'_> {
        Input { bars: &self.bars, times: &self.times, splits: &self.splits }
    }
}

/// Where the gates get their data.
pub trait Market: Send + Sync {
    /// The universe, the top first.
    fn universe(&self) -> Result<Vec<String>, String>;
    /// A symbol's whole daily history.
    fn daily(&self, symbol: &str) -> Result<Series, String>;
}

/// The gates' errors.
#[derive(Debug, thiserror::Error)]
pub enum GateError {
    #[error("{0}")]
    Store(#[from] StoreError),
    #[error("no program {0}")]
    NoProgram(String),
    #[error("{0}")]
    Run(String),
}

/// A day's New York midnight, epoch seconds.
#[must_use]
pub fn day((y, m, d): (i16, i8, i8)) -> i64 {
    norsty_core::time::ny_midnight(jiff::civil::date(y, m, d))
}

/// What a period's run of a program measured over the gate's symbols.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Measure {
    pub symbols: usize,
    pub days: usize,
    pub trades: usize,
    /// Per-day Sharpe of the equal-weight portfolio of the symbols' runs.
    pub sharpe: f64,
    pub total_return: f64,
    /// The portfolio's deepest fall from a peak, a positive fraction.
    pub max_drawdown: f64,
    pub spy_max_drawdown: f64,
}

fn drawdown(equity: impl IntoIterator<Item = f64>) -> f64 {
    let (mut peak, mut worst) = (f64::MIN, 0.0f64);
    for e in equity {
        peak = peak.max(e);
        if peak > 0.0 {
            worst = worst.max(1.0 - e / peak);
        }
    }
    worst
}

/// Runs `program` on the first [`GATE_SYMBOLS`] symbols over `from..to` and measures the
/// equal-weight portfolio of their runs.
pub fn measure(
    program: &norsty_dsl::Program,
    market: &dyn Market,
    from: i64,
    to: i64,
) -> Result<Measure, String> {
    measure_runs(program, market, from, to, Start::AtFrom)
}

/// As [`measure`], but each run starts at the first bar of history and only the days from
/// `from` on are measured: a program on paper since `from` carries its chart and its
/// positions in from before (the retirement rule of the autonomous mode).
pub fn measure_since(
    program: &norsty_dsl::Program,
    market: &dyn Market,
    from: i64,
    to: i64,
) -> Result<Measure, String> {
    measure_runs(program, market, from, to, Start::FromHistory)
}

/// Where a measured run starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    AtFrom,
    FromHistory,
}

fn measure_runs(
    program: &norsty_dsl::Program,
    market: &dyn Market,
    from: i64,
    to: i64,
    start: Start,
) -> Result<Measure, String> {
    let config = Config::default();
    let mut by_day: BTreeMap<i64, (f64, usize)> = BTreeMap::new();
    let (mut symbols, mut trades) = (0usize, 0usize);
    for symbol in market.universe()?.iter().take(GATE_SYMBOLS) {
        let Ok(series) = market.daily(symbol) else { continue };
        let cut = match start {
            Start::AtFrom => series.window(from, to),
            Start::FromHistory => series.window(i64::MIN, to),
        };
        if cut.times.iter().filter(|t| **t >= from).count() < 20 || cut.bars.len() < 60 {
            continue;
        }
        let report: Report = norsty_backtest::run(
            crate::relative::running(program, market, &cut.times),
            cut.input(),
            &config,
        )
        .map_err(|e| e.to_string())?;
        symbols += 1;
        trades += report
            .trades
            .iter()
            .filter(|t| cut.times.get(t.entry_bar).is_some_and(|e| *e >= from))
            .count();
        let measured = cut
            .times
            .iter()
            .zip(ledger::returns(&report, config.cash))
            .filter(|(t, _)| **t >= from);
        for (t, r) in measured {
            let slot = by_day.entry(*t).or_insert((0.0, 0));
            slot.0 += r;
            slot.1 += 1;
        }
    }
    let rets: Vec<f64> = by_day.values().map(|(sum, n)| sum / *n as f64).collect();
    let mut equity = 1.0;
    let curve: Vec<f64> = rets
        .iter()
        .map(|r| {
            equity *= 1.0 + r;
            equity
        })
        .collect();
    let spy = market.daily("SPY")?.window(from, to);
    Ok(Measure {
        symbols,
        days: rets.len(),
        trades,
        sharpe: ledger::sharpe(&rets),
        total_return: equity - 1.0,
        max_drawdown: drawdown(curve),
        spy_max_drawdown: drawdown(spy.bars.iter().map(|b| b.close)),
    })
}

/// The gates of one store over one market.
pub struct Gates<'a> {
    pub store: &'a Store,
    pub market: &'a dyn Market,
    /// The trial ledger (`data/trials.jsonl`).
    pub ledger: PathBuf,
    pub now_ms: i64,
}

impl std::fmt::Debug for Gates<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gates").field("ledger", &self.ledger).finish_non_exhaustive()
    }
}

impl Gates<'_> {
    fn family(name: &str) -> String {
        format!("program/{name}")
    }

    /// The nearest earlier program of another name by its rules, when near enough to be the
    /// same idea renamed (plan Q2).
    fn near(
        &self,
        stored: &Stored,
        program: &norsty_dsl::Program,
    ) -> Result<Option<Near>, GateError> {
        let mut best: Option<Near> = None;
        for other in self.store.list()? {
            if other.name == stored.name || other.created_ms > stored.created_ms {
                continue;
            }
            let Ok(parsed) = norsty_dsl::parse(&other.source) else { continue };
            let distance = norsty_dsl::identity::distance(program, &parsed);
            if distance <= NEAR && best.as_ref().is_none_or(|b| distance < b.distance) {
                best = Some(Near { program: other.id(), distance });
            }
        }
        Ok(best)
    }

    fn trial(
        &self,
        stored: &Stored,
        identity: &str,
        gate: Gate,
        m: &Measure,
        near: Option<Near>,
    ) -> Trial {
        Trial {
            family: Self::family(&stored.name),
            symbol: format!("top{GATE_SYMBOLS}"),
            params: format!("v{} gate={}", stored.version, gate.name()),
            at: self.now_ms / 1000,
            bars: m.days,
            sharpe: m.sharpe,
            total_return: m.total_return,
            trades: m.trades,
            world: "history".to_owned(),
            lineage: stored.parent.clone(),
            identity: Some(identity.to_owned()),
            near,
        }
    }

    /// Runs `name`'s version (the latest when `None`) through the gates it has not passed,
    /// in order, up to `through` or the first that does not pass. What every gate gave, in
    /// order, the earlier ones included.
    pub fn run(
        &self,
        name: &str,
        version: Option<u32>,
        through: Gate,
    ) -> Result<(Stored, Vec<GateRow>), GateError> {
        let stored =
            self.store.get(name, version)?.ok_or_else(|| GateError::NoProgram(name.to_owned()))?;
        let program = norsty_dsl::parse(&stored.source)
            .map_err(|e| GateError::Run(norsty_dsl::render(&stored.source, &e)))?;
        for gate in Gate::ORDER.into_iter().filter(|g| *g <= through) {
            let rows = self.store.gates(&stored.name, stored.version)?;
            let last = rows.iter().rev().find(|r| r.gate == gate);
            match last.map(|r| r.outcome) {
                Some(Outcome::Passed) => continue,
                Some(Outcome::Failed) => break,
                Some(Outcome::Pending) | None => {}
            }
            let row = self.check(gate, &stored, &program, &rows)?;
            self.store.record(&stored.name, stored.version, &row)?;
            if row.outcome != Outcome::Passed {
                break;
            }
        }
        let rows = self.store.gates(&stored.name, stored.version)?;
        Ok((stored, rows))
    }

    fn row(&self, gate: Gate, outcome: Outcome, details: Value) -> GateRow {
        GateRow { gate, outcome, at_ms: self.now_ms, details }
    }

    fn check(
        &self,
        gate: Gate,
        stored: &Stored,
        program: &norsty_dsl::Program,
        rows: &[GateRow],
    ) -> Result<GateRow, GateError> {
        let passed = |ok: bool| if ok { Outcome::Passed } else { Outcome::Failed };
        // What the program does, apart from how it is written: the trials' identity.
        let identity = norsty_dsl::identity::identity(program);
        Ok(match gate {
            Gate::Checker => self.row(gate, Outcome::Passed, json!({ "program": stored.id() })),
            Gate::Scenarios => {
                let failures = crate::scenarios::check(program);
                self.row(gate, passed(failures.is_empty()), json!({ "failures": failures }))
            }
            Gate::Simulation => {
                let m = measure(program, self.market, day(AGENTS_FROM), day(HELD_OUT_FROM))
                    .map_err(GateError::Run)?;
                let near = self.near(stored, program)?;
                ledger::append(
                    &self.ledger,
                    &[self.trial(stored, &identity, gate, &m, near.clone())],
                )
                .map_err(|e| GateError::Run(e.to_string()))?;
                let trials =
                    ledger::load(&self.ledger).map_err(|e| GateError::Run(e.to_string()))?;
                // The same rules resubmitted count once.
                let family: Vec<f64> = ledger::one_per_identity(trials.iter().filter(|t| {
                    t.family == Self::family(&stored.name) && t.params.ends_with("gate=simulation")
                }))
                .iter()
                .map(|t| t.sharpe)
                .collect();
                let luck = norsty_backtest::stats::expected_max_sharpe(&family);
                let ok = m.trades >= MIN_TRADES
                    && m.sharpe - luck > 0.0
                    && m.max_drawdown <= m.spy_max_drawdown;
                self.row(
                    gate,
                    passed(ok),
                    json!({ "measure": m, "family_tries": family.len(), "luck_sharpe": luck, "deflated": m.sharpe - luck, "near": near }),
                )
            }
            Gate::HeldOut => {
                // Rules already checked on the held-out period, however written, answer the
                // same: no try is spent and no trial is added for them again.
                let seen = ledger::load(&self.ledger)
                    .map_err(|e| GateError::Run(e.to_string()))?
                    .into_iter()
                    .find(|t| {
                        t.family == Self::family(&stored.name)
                            && t.params.ends_with(&format!("gate={}", Gate::HeldOut.name()))
                            && t.identity.as_deref() == Some(identity.as_str())
                    });
                if let Some(earlier) = seen {
                    let m = measure(program, self.market, day(HELD_OUT_FROM), self.now_ms / 1000)
                        .map_err(GateError::Run)?;
                    let ok = m.trades >= MIN_HELD_OUT_TRADES
                        && m.sharpe > 0.0
                        && m.max_drawdown <= m.spy_max_drawdown;
                    return Ok(self.row(
                        gate,
                        passed(ok),
                        json!({ "measure": m, "repeat_of": earlier.params }),
                    ));
                }
                let tries = self.store.held_out_tries(&stored.name)?;
                if tries >= HELD_OUT_TRIES {
                    return Ok(self.row(gate, Outcome::Failed, json!({ "reason": "the family has no held-out checks left", "tries": tries })));
                }
                let tries = self.store.spend_held_out(&stored.name)?;
                let m = measure(program, self.market, day(HELD_OUT_FROM), self.now_ms / 1000)
                    .map_err(GateError::Run)?;
                let near = self.near(stored, program)?;
                ledger::append(&self.ledger, &[self.trial(stored, &identity, gate, &m, near)])
                    .map_err(|e| GateError::Run(e.to_string()))?;
                let ok = m.trades >= MIN_HELD_OUT_TRADES
                    && m.sharpe > 0.0
                    && m.max_drawdown <= m.spy_max_drawdown;
                self.row(gate, passed(ok), json!({ "measure": m, "tries": tries }))
            }
            Gate::Emulator => {
                let checks =
                    crate::emulator::check(program, self.market).map_err(GateError::Run)?;
                let ok = checks.iter().all(|c| c["agrees"] == true);
                self.row(gate, passed(ok), json!({ "runs": checks }))
            }
            Gate::Shadow => {
                let started = rows
                    .iter()
                    .find(|r| r.gate == Gate::Shadow)
                    .and_then(|r| r.details["started_ms"].as_i64())
                    .unwrap_or(self.now_ms);
                let (days, decisions) = self.shadow(program, started).map_err(GateError::Run)?;
                let ok = days >= SHADOW_DAYS && decisions >= SHADOW_DECISIONS;
                let outcome = if ok { Outcome::Passed } else { Outcome::Pending };
                self.row(
                    gate,
                    outcome,
                    json!({ "started_ms": started, "days": days, "decisions": decisions }),
                )
            }
            Gate::Paper => self.row(
                gate,
                Outcome::Pending,
                json!({ "waits_for": "the autonomous paper mode (plan R7)" }),
            ),
        })
    }

    /// Trading days since `started_ms` (SPY's bars) and the program's decisions over the
    /// gate's symbols on bars after it, both only up to the gates' now: a run on history
    /// (the runtime's clock in the past) must not count the bars after its moment.
    fn shadow(
        &self,
        program: &norsty_dsl::Program,
        started_ms: i64,
    ) -> Result<(usize, usize), String> {
        let after = started_ms / 1000;
        let until = self.now_ms / 1000 + 1;
        let spy = self.market.daily("SPY")?.window(i64::MIN, until);
        let days = spy.times.iter().filter(|t| **t > after).count();
        let mut decisions = 0usize;
        for symbol in self.market.universe()?.iter().take(GATE_SYMBOLS) {
            let Ok(whole) = self.market.daily(symbol) else { continue };
            let series = whole.window(i64::MIN, until);
            let report = norsty_backtest::run(
                crate::relative::running(program, self.market, &series.times),
                series.input(),
                &Config::default(),
            )
            .map_err(|e| e.to_string())?;
            decisions += report
                .decisions
                .iter()
                .filter(|d| series.times.get(d.bar).is_some_and(|t| *t > after))
                .count();
        }
        Ok((days, decisions))
    }
}
