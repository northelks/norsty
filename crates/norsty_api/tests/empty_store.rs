//! The views on a store nothing has run in yet: empty answers, not errors, so a fresh
//! install's Terminal shows empty states.

use norsty_api::Api;
use norsty_proto::research::Atlas;

fn api(dir: &std::path::Path) -> Api {
    let mut settings = norsty_core::config::Settings::load();
    settings.data = dir.to_path_buf();
    Api::new(settings)
}

#[test]
fn a_fresh_store_answers_empty() {
    let dir = tempfile::tempdir().unwrap();
    let api = api(dir.path());
    assert!(matches!(api.atlas().unwrap(), Atlas::Missing { .. }));
    let ledger = api.ledger().unwrap();
    assert_eq!((ledger.trials, ledger.families.len()), (0, 0));
    assert!(api.programs().unwrap().programs.is_empty());
    assert!(api.theses().unwrap().theses.is_empty());
    assert!(api.log(None, 10).unwrap().rows.is_empty());
    assert!(api.memory().unwrap().facts.is_empty());
    assert!(api.analogues("AAPL", i64::MAX, 5).unwrap().is_empty());
}

#[test]
fn lessons_are_ranked_by_meaning() {
    let embed = norsty_search::HashedWords;
    let lessons = vec![
        "volume dried up before the gap".to_owned(),
        "a triple top above a bullish line held for weeks".to_owned(),
        "news moved the stock".to_owned(),
    ];
    let ranked = norsty_api::memory::by_meaning(
        &embed,
        "triple top breakouts above the bullish 45 line",
        lessons,
    )
    .unwrap();
    assert!(ranked[0].contains("triple top"), "{ranked:?}");
    assert_eq!(ranked.len(), 3);
}

#[test]
fn a_near_copy_of_a_lesson_repeats_it() {
    use norsty_programs::theses::{Direction, NewThesis, verdict};
    let dir = tempfile::tempdir().unwrap();
    let api = api(dir.path());
    let store = norsty_programs::Store::open(&norsty_api::paths::programs(dir.path())).unwrap();
    let make = |made_ms| NewThesis {
        symbol: "SPY".into(),
        direction: Direction::Up,
        claim: "up".into(),
        columns: 3,
        days: 20,
        author: "researcher".into(),
        made_ms,
        made_close: 100.0,
    };
    let (first, second) =
        (store.add_thesis(&make(1_000)).unwrap(), store.add_thesis(&make(2_000)).unwrap());
    let platitude = "Reassess the trend and confirm the pattern before acting on a breakout.";
    let v = verdict(Direction::Up, 100.0, 103.0, 1.0);
    store.audit_thesis(first, v, platitude, None, 5_000).unwrap();
    let again = "Reassess the trend and confirm the pattern before acting on any breakout.";
    assert_eq!(api.lesson_repeats(second, again, 5_000).unwrap(), Some(first));
    let other = "A one-box triple top breakout fell back into its pattern within two columns.";
    assert_eq!(api.lesson_repeats(second, other, 5_000).unwrap(), None);
}

#[test]
fn similar_programs_rank_by_meaning_one_per_rule_set() {
    use norsty_proto::research::SimilarProgramsArgs;
    let dir = tempfile::tempdir().unwrap();
    let api = api(dir.path());
    let store = norsty_programs::Store::open(&norsty_api::paths::programs(dir.path())).unwrap();
    let trend = include_str!("../../norsty_dsl/tests/golden/pnf-trend.nrs");
    store.submit(trend, "writer", "trend breakouts above the support line", 1).unwrap();
    // The same rules again as version 2: one identity.
    let again = trend
        .replace("(version 1)", "(version 2)")
        .replace("(pattern double triple multiple)", "(pattern triple double multiple)");
    store.submit(&again, "writer", "trend breakouts above the support line, again", 2).unwrap();
    let exits = include_str!("../../norsty_dsl/tests/golden/count-exits.nrs");
    store.submit(exits, "writer", "exit at the count's target or after twelve columns", 3).unwrap();
    let found = api
        .similar_programs(&SimilarProgramsArgs {
            text: "exit at the count target after columns".into(),
            k: Some(5),
            as_of_ms: None,
            source: None,
        })
        .unwrap();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].program.starts_with("count-exits"), "{found:?}");
    assert!(
        found.iter().any(|p| p.program == "pnf-trend@2"),
        "the newest of an identity: {found:?}"
    );
    let before = api
        .similar_programs(&SimilarProgramsArgs {
            text: "anything".into(),
            k: None,
            as_of_ms: Some(1),
            source: None,
        })
        .unwrap();
    assert_eq!(before.len(), 1, "only what was stored by then: {before:?}");
    // A draft of the trend rules: whatever the text says, the same rules come first.
    let by_rules = api
        .similar_programs(&SimilarProgramsArgs {
            text: "exit at the count target after columns".into(),
            k: None,
            as_of_ms: None,
            source: Some(trend.replace("\"pnf-trend\"", "\"draft\"")),
        })
        .unwrap();
    assert!(by_rules[0].program.starts_with("pnf-trend"), "{by_rules:?}");
    assert!(by_rules[0].distance.is_some_and(|d| d < 1e-9), "{by_rules:?}");
    assert!(by_rules[1].distance.is_some_and(|d| d > 0.0), "{by_rules:?}");
}

#[test]
fn the_funnel_counts_where_each_program_stands() {
    use norsty_programs::{Gate, GateRow, Outcome};
    let dir = tempfile::tempdir().unwrap();
    let api = api(dir.path());
    let store = norsty_programs::Store::open(&norsty_api::paths::programs(dir.path())).unwrap();
    let trend = include_str!("../../norsty_dsl/tests/golden/pnf-trend.nrs");
    let exits = include_str!("../../norsty_dsl/tests/golden/count-exits.nrs");
    store.submit(trend, "writer", "a", 1).unwrap();
    store.submit(exits, "writer", "b", 2).unwrap();
    let row = |gate, outcome| GateRow { gate, outcome, at_ms: 1, details: serde_json::Value::Null };
    for (gate, outcome) in [
        (Gate::Checker, Outcome::Passed),
        (Gate::Scenarios, Outcome::Passed),
        (Gate::Simulation, Outcome::Failed),
    ] {
        store.record("pnf-trend", 1, &row(gate, outcome)).unwrap();
    }
    // A second run of a gate: the last result is where the program stands.
    store.record("count-exits", 1, &row(Gate::Checker, Outcome::Failed)).unwrap();
    store.record("count-exits", 1, &row(Gate::Checker, Outcome::Passed)).unwrap();
    store.record("count-exits", 1, &row(Gate::Scenarios, Outcome::Pending)).unwrap();
    let funnel = api.gate_funnel().unwrap();
    assert_eq!(funnel.programs, 2);
    let at = |i: usize| {
        let s = funnel.stages[i];
        (s.reached, s.passed, s.failed, s.pending)
    };
    assert_eq!(at(0), (2, 2, 0, 0), "checker");
    assert_eq!(at(1), (2, 1, 0, 1), "scenarios");
    assert_eq!(at(2), (1, 0, 1, 0), "simulation");
    assert_eq!(at(3), (0, 0, 0, 0), "held-out");
    assert_eq!(funnel.stages.len(), 7);
}

#[test]
fn the_family_curve_holds_the_best_against_luck() {
    use norsty_backtest::ledger::{Trial, append};
    use norsty_proto::research::FamilyCurveArgs;
    let dir = tempfile::tempdir().unwrap();
    let api = api(dir.path());
    let trial = |at: i64, sharpe: f64, identity: &str| Trial {
        family: "f".into(),
        symbol: "S".into(),
        params: String::new(),
        at,
        bars: 1000,
        sharpe,
        total_return: 0.0,
        trades: 10,
        world: "history".into(),
        lineage: None,
        identity: Some(identity.into()),
        near: None,
    };
    let tries = [
        trial(1, 0.02, "a"),
        trial(2, 0.05, "b"),
        trial(3, -0.01, "c"),
        // The same rules again: counted once.
        trial(4, 0.09, "b"),
        trial(5, 0.01, "d"),
        trial(6, 0.00, "e"),
    ];
    append(&norsty_api::paths::trials(dir.path()), &tries).unwrap();
    let curve = api.family_curve(&FamilyCurveArgs { family: "f".into() }).unwrap();
    let best: Vec<f64> = curve.points.iter().map(|p| p.best_sharpe).collect();
    assert_eq!(best, vec![0.02, 0.05, 0.05, 0.05, 0.05], "the repeat of b is not a new try");
    assert_eq!(curve.points.last().map(|p| p.tries), Some(5));
    assert!(curve.points[0].deflated.is_none(), "one try has no luck to beat");
    // Luck grows with tries, so the same best is worth less.
    let deflated: Vec<f64> = curve.points.iter().filter_map(|p| p.deflated).collect();
    assert!(deflated.windows(2).skip(1).all(|w| w[1] <= w[0] + 1e-12), "{deflated:?}");
}
