//! The programs over random series (plan L4, properties): they never read a later bar,
//! their targets stay within 0..1, and every decision has its reason at that bar: a signal,
//! or the stop.

use norsty_sim::market;
use norsty_strategies::{Params, all};
use norsty_strategy::{Driver, Trace, run};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn no_look_ahead(seed in 0u64..10_000, cut in 50usize..400) {
        let bars = market::random_walk(seed, 400, 0.0003, 0.012);
        for entry in all() {
            let whole = run(entry.make(&Params::default()).unwrap(), &bars).unwrap();
            let prefix = run(entry.make(&Params::default()).unwrap(), &bars[..cut]).unwrap();
            let known: Vec<_> = whole.iter().filter(|d| d.bar < cut).copied().collect();
            prop_assert_eq!(prefix, known);
        }
    }

    #[test]
    fn targets_stay_in_bounds_and_have_a_reason(seed in 0u64..10_000) {
        let bars = market::random_walk(seed, 400, 0.0, 0.015);
        for entry in all() {
            let mut driver = Driver::new(entry.make(&Params::default()).unwrap()).unwrap().traced(Trace::On);
            let decisions: Vec<_> = bars.iter().filter_map(|b| driver.bar(*b)).collect();
            let trace = driver.take_trace();
            for d in &decisions {
                prop_assert!((0.0..=1.0).contains(&d.target));
                let step = trace.iter().find(|s| s.bar == d.bar);
                let reason = step.is_some_and(|s| {
                    !s.events.is_empty() || s.notes.iter().any(|n| n.starts_with("stop:"))
                });
                prop_assert!(reason, "a decision at bar {} without a signal or the stop", d.bar);
            }
        }
    }
}
