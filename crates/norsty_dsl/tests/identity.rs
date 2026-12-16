//! A program's identity, distance and diff (plan N0).

use norsty_dsl::identity::{diff, distance, identity};
use norsty_dsl::parse;

const BASE: &str = r#"
(strategy "pnf-trend"
  (version 1)
  (chart (box-pct 1.0) (reversal 3) (method close))
  (entry long
    (on-signal buy (pattern double triple multiple))
    (when (and (above-trend-line) (> (close) (high (col X -2))))))
  (exit (on-signal sell (pattern double triple multiple)))
  (stop (initial (- (low (col O -1)) (boxes 1))))
  (risk (max-risk-pct 0.5) (max-positions 3)))
"#;

/// The same rules: patterns and `and` operands reordered, a comment, another name and
/// version.
const SAME: &str = r#"
; the same rules, written otherwise
(strategy "trend-again"
  (version 7)
  (chart (box-pct 1.0) (reversal 3) (method close))
  (entry long
    (on-signal buy (pattern multiple double triple))
    (when (and (> (close) (high (col X -2))) (above-trend-line))))
  (exit (on-signal sell (pattern triple double multiple)))
  (stop (initial (- (low (col O -1)) (boxes 1))))
  (risk (max-risk-pct 0.5) (max-positions 3)))
"#;

fn program(text: &str) -> norsty_dsl::Program {
    parse(text).unwrap_or_else(|e| panic!("{}", norsty_dsl::render(text, &e)))
}

#[test]
fn how_a_program_is_written_does_not_change_its_identity() {
    let (base, same) = (program(BASE), program(SAME));
    assert_eq!(identity(&base), identity(&same));
    assert_eq!(distance(&base, &same), 0.0);
    assert!(diff(&base, &same).is_empty(), "{:?}", diff(&base, &same));
}

#[test]
fn a_changed_rule_is_a_new_identity_near_the_old() {
    let base = program(BASE);
    let wider = program(&BASE.replace("(max-risk-pct 0.5)", "(max-risk-pct 1.0)"));
    assert_ne!(identity(&base), identity(&wider));
    let near = distance(&base, &wider);
    assert!(near > 0.0 && near < 0.3, "{near}");
    let changes = diff(&base, &wider);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].part, "risk");
    assert!(changes[0].was.as_deref().is_some_and(|w| w.contains("0.5")));
    // Another program altogether is far.
    let other = program(include_str!("golden/catapult-trail.nrs"));
    assert!(distance(&base, &other) > near);
}
