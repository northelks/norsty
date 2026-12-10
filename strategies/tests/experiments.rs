//! Knockouts and the perturbation test on the programs (plan L4, experiments).

use std::collections::BTreeMap;

use norsty_sim::experiment::{knockouts, perturbation};
use norsty_sim::market;
use norsty_strategies::{Params, pnf_trend};

fn program() -> norsty_dsl::Program {
    norsty_dsl::parse(pnf_trend::ENTRY.source).unwrap()
}

#[test]
fn knocking_out_the_trend_condition_changes_the_trades() {
    let bars = market::random_walk(5, 800, 0.0005, 0.012);
    let base = program();
    let make = |block: Option<&str>| {
        norsty_dsl::Running::new(block.map_or_else(|| base.clone(), |b| base.without(b)))
    };
    let (_, rows) = knockouts(make, &base.blocks(), &bars).unwrap();
    assert_eq!(rows.iter().map(|r| r.block.as_str()).collect::<Vec<_>>(), ["entry-when", "exit-1"]);
    let when = rows.iter().find(|r| r.block == "entry-when").unwrap();
    assert!(when.changed > 0, "{rows:?}");
}

#[test]
fn the_perturbation_test_counts_flipped_decisions() {
    let columns = market::from_odds(9, &BTreeMap::new(), 2, 30, 3);
    let p = perturbation(|| pnf_trend::ENTRY.make(&Params::default()).unwrap(), &columns).unwrap();
    assert!(p.tried >= columns.len(), "{p:?}");
    assert!((0.0..=1.0).contains(&p.fragility()));
    assert!(p.decisions > 0, "the market gave the strategy something to do: {p:?}");
}
