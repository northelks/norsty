//! The store and the gates on a synthetic market: versions only go up, a version walks the
//! gates in order and stops at the first that does not pass, the held-out check is counted
//! per family and shows agents only passed or failed.

use std::collections::BTreeMap;

use norsty_pnf::Bar;
use norsty_programs::gates::{AGENTS_FROM, HELD_OUT_TRIES, day};
use norsty_programs::{Gate, Gates, Market, Outcome, Series, Store, for_agents};

const PNF_TREND: &str = include_str!("../../../strategies/pnf_trend.nrs");

/// Daily random walks from 2016 to the end of 2025, one a symbol, SPY among them.
struct Synthetic {
    series: BTreeMap<String, Series>,
}

impl Synthetic {
    fn new(symbols: usize) -> Self {
        let start = day(AGENTS_FROM);
        let mut series = BTreeMap::new();
        for i in 0..symbols {
            let name = if i == 0 { "SPY".to_owned() } else { format!("S{i:03}") };
            let walk = norsty_sim::market::random_walk(i as u64 + 1, 2_500, 0.0004, 0.014);
            let bars: Vec<Bar> = walk;
            let times: Vec<i64> =
                (0..bars.len() as i64).map(|d| start + d * 86_400 * 7 / 5).collect();
            series.insert(name, Series { bars, times, splits: Vec::new() });
        }
        Self { series }
    }
}

impl Market for Synthetic {
    fn universe(&self) -> Result<Vec<String>, String> {
        Ok(self.series.keys().cloned().collect())
    }

    fn daily(&self, symbol: &str) -> Result<Series, String> {
        self.series.get(symbol).cloned().ok_or_else(|| format!("no {symbol}"))
    }
}

#[test]
fn versions_only_go_up_and_keep_their_lineage() {
    let store = Store::in_memory().unwrap();
    let v1 = store.submit(PNF_TREND, "writer", "trend breakouts", 1).unwrap();
    assert_eq!((v1.version, v1.parent), (1, None));
    assert!(store.submit(PNF_TREND, "writer", "again", 2).is_err(), "the same version twice");
    let v2 = store
        .submit(&PNF_TREND.replace("(version 1)", "(version 2)"), "writer", "tighter", 3)
        .unwrap();
    assert_eq!(v2.parent.as_deref(), Some("pnf-trend@1"));
    assert!(store.submit("(strategy", "writer", "", 4).is_err(), "a text that does not check");
    assert_eq!(store.list().unwrap().len(), 2);
}

#[test]
fn a_version_walks_the_gates_in_order_and_agents_see_no_held_out_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::in_memory().unwrap();
    store.submit(PNF_TREND, "writer", "trend breakouts", 1).unwrap();
    let market = Synthetic::new(12);
    let now_ms = (day((2026, 1, 1)) + 3_600) * 1000;
    let gates =
        Gates { store: &store, market: &market, ledger: dir.path().join("trials.jsonl"), now_ms };
    let (_, rows) = gates.run("pnf-trend", None, Gate::HeldOut).unwrap();
    assert_eq!(rows[0].gate, Gate::Checker);
    assert_eq!(rows[1].gate, Gate::Scenarios);
    assert_eq!(rows[1].outcome, Outcome::Passed, "{:?}", rows[1].details);
    let sim = rows.iter().find(|r| r.gate == Gate::Simulation).expect("the simulation ran");
    assert!(sim.details["measure"]["symbols"].as_u64().unwrap() >= 10, "{:?}", sim.details);
    // Gates run in order: nothing after the first gate that did not pass.
    let stop = rows.iter().position(|r| r.outcome != Outcome::Passed);
    if let Some(i) = stop {
        assert_eq!(i + 1, rows.len(), "{rows:?}");
    }
    // Every simulation is a ledger trial of the family.
    let trials = norsty_backtest::ledger::load(&dir.path().join("trials.jsonl")).unwrap();
    assert!(trials.iter().any(|t| t.family == "program/pnf-trend"));
    if let Some(held) = for_agents(&rows).iter().find(|r| r["gate"] == "held-out") {
        assert!(held["details"].get("measure").is_none(), "{held}");
    }
}

#[test]
fn a_family_has_a_few_held_out_tries() {
    let store = Store::in_memory().unwrap();
    for _ in 0..HELD_OUT_TRIES {
        store.spend_held_out("pnf-trend").unwrap();
    }
    assert_eq!(store.held_out_tries("pnf-trend").unwrap(), HELD_OUT_TRIES);
    assert_eq!(store.held_out_tries("other").unwrap(), 0);
}

#[test]
fn the_scenarios_gate_catches_a_program_that_never_leaves() {
    // A stop so far away that the gap does not reach it, and no exit: still open after it.
    let stubborn = PNF_TREND
        .replace("(exit\n    (on-signal sell (pattern double triple multiple)))\n", "")
        .replace("(boxes 1)", "(boxes 60)");
    let program = norsty_dsl::parse(&stubborn).unwrap();
    let failures = norsty_programs::scenarios::check(&program);
    assert!(failures.iter().any(|f| f.contains("gap")), "{failures:?}");
    assert!(norsty_programs::scenarios::check(&norsty_dsl::parse(PNF_TREND).unwrap()).is_empty());
}

#[test]
fn shadow_on_history_counts_no_bar_after_its_now() {
    // A run on history: the gates' now is mid-series, and the market already holds the
    // bars after it. Shadow starts now, so it has seen no day and no decision yet.
    let dir = tempfile::tempdir().unwrap();
    let store = Store::in_memory().unwrap();
    store.submit(PNF_TREND, "writer", "trend breakouts", 1).unwrap();
    for gate in [Gate::Checker, Gate::Scenarios, Gate::Simulation, Gate::HeldOut, Gate::Emulator] {
        let row = norsty_programs::GateRow {
            gate,
            outcome: Outcome::Passed,
            at_ms: 1,
            details: serde_json::json!({}),
        };
        store.record("pnf-trend", 1, &row).unwrap();
    }
    let market = Synthetic::new(12);
    let now_ms = day((2020, 6, 1)) * 1000;
    let gates =
        Gates { store: &store, market: &market, ledger: dir.path().join("trials.jsonl"), now_ms };
    let (_, rows) = gates.run("pnf-trend", None, Gate::Shadow).unwrap();
    let shadow = rows.iter().find(|r| r.gate == Gate::Shadow).expect("shadow ran");
    assert_eq!(shadow.outcome, Outcome::Pending, "{:?}", shadow.details);
    assert_eq!(shadow.details["days"], 0, "{:?}", shadow.details);
    assert_eq!(shadow.details["decisions"], 0, "{:?}", shadow.details);
}

/// A version whose rules are the earlier one's, however written, spends no held-out try and
/// adds no held-out trial: it can learn nothing new there (plan N0).
#[test]
fn the_same_rules_resubmitted_spend_no_held_out_try() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("trials.jsonl");
    let store = Store::in_memory().unwrap();
    let pass_up_to_held_out = |version: u32| {
        for gate in [Gate::Checker, Gate::Scenarios, Gate::Simulation] {
            let row = norsty_programs::GateRow {
                gate,
                outcome: Outcome::Passed,
                at_ms: 1,
                details: serde_json::json!({}),
            };
            store.record("pnf-trend", version, &row).unwrap();
        }
    };
    store.submit(PNF_TREND, "writer", "trend breakouts", 1).unwrap();
    pass_up_to_held_out(1);
    let market = Synthetic::new(12);
    let now_ms = (day((2026, 1, 1)) + 3_600) * 1000;
    let gates = Gates { store: &store, market: &market, ledger: ledger.clone(), now_ms };
    gates.run("pnf-trend", Some(1), Gate::HeldOut).unwrap();
    assert_eq!(store.held_out_tries("pnf-trend").unwrap(), 1);
    let held = |trials: &[norsty_backtest::ledger::Trial]| {
        trials.iter().filter(|t| t.params.ends_with("gate=held-out")).count()
    };
    assert_eq!(held(&norsty_backtest::ledger::load(&ledger).unwrap()), 1);

    // Version 2: the same rules, the pattern lists in another order and a comment.
    let same = PNF_TREND
        .replace("(version 1)", "(version 2)")
        .replace("(pattern double triple multiple)", "(pattern multiple triple double)");
    let same = format!("; written again\n{same}");
    store.submit(&same, "writer", "the same, reworded", 2).unwrap();
    pass_up_to_held_out(2);
    let (_, rows) = gates.run("pnf-trend", Some(2), Gate::HeldOut).unwrap();
    let row = rows.iter().find(|r| r.gate == Gate::HeldOut).expect("the held-out gate ran");
    assert!(row.details.get("repeat_of").is_some(), "{:?}", row.details);
    assert_eq!(store.held_out_tries("pnf-trend").unwrap(), 1, "a try spent on the same rules");
    assert_eq!(held(&norsty_backtest::ledger::load(&ledger).unwrap()), 1);
}

#[test]
fn the_same_rules_under_another_name_are_noted_as_near() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("trials.jsonl");
    let store = Store::in_memory().unwrap();
    store.submit(PNF_TREND, "writer", "trend breakouts", 1).unwrap();
    // Later, the same rules renamed, a pattern list reordered.
    let renamed = PNF_TREND
        .replace("\"pnf-trend\"", "\"breakout-again\"")
        .replace("(pattern double triple multiple)", "(pattern multiple triple double)");
    store.submit(&renamed, "writer", "breakouts, again", 2).unwrap();
    let market = Synthetic::new(8);
    let now_ms = (day((2026, 1, 1)) + 3_600) * 1000;
    let gates = Gates { store: &store, market: &market, ledger: ledger.clone(), now_ms };
    gates.run("pnf-trend", None, Gate::Simulation).unwrap();
    gates.run("breakout-again", None, Gate::Simulation).unwrap();
    let trials = norsty_backtest::ledger::load(&ledger).unwrap();
    let first = trials.iter().find(|t| t.family == "program/pnf-trend").unwrap();
    let second = trials.iter().find(|t| t.family == "program/breakout-again").unwrap();
    assert_eq!(first.near, None, "nothing came before it");
    let near = second.near.as_ref().expect("the renamed copy is noted");
    assert_eq!(near.program, "pnf-trend@1");
    assert!(near.distance < 1e-9, "{near:?}");
}
