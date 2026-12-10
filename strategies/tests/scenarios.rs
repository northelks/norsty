//! Every program on its synthetic P&F cases (plan L4, scenarios), kept beside it in its
//! module: each a token string built into bars that make exactly that chart. The programs
//! check, and their text is canonical.

use norsty_sim::scenario::check;
use norsty_strategies::{Params, all};

#[test]
fn every_program_checks_is_canonical_and_passes_its_scenarios() {
    for entry in all() {
        assert_eq!(norsty_dsl::canonical(entry.source).unwrap(), entry.source, "{}", entry.name);
        let results = check(|| entry.make(&Params::default()).unwrap(), entry.scenarios);
        let failed: Vec<_> = results.iter().filter(|(_, r)| r.is_err()).collect();
        assert!(failed.is_empty(), "{}: {failed:#?}", entry.name);
    }
}
