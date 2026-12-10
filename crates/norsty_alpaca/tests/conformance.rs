//! The conformance suite against Alpaca's mocked API: every check and fault drill holds
//! and the journal's invariants are clean after each.

use norsty_alpaca::conformance::{self, MockSubject};

#[tokio::test]
async fn alpaca_on_its_mock_conforms() {
    let d = tempfile::tempdir().unwrap();
    for r in conformance::run(MockSubject::start, d.path()).await {
        let c = r.expect("the check ran");
        assert!(!c.skipped, "{}: skipped", c.name);
        assert!(c.held, "{}: {} — {:?} {:?}", c.name, c.hypothesis, c.notes, c.broken);
    }
}

#[test]
fn the_live_clock_waits_for_a_stale_stream() {
    let c = conformance::drills::stale_stream();
    assert!(c.held, "{}: {:?} {:?}", c.name, c.notes, c.broken);
}
