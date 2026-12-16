//! The program in English and the checker's lints (plan N5).

use norsty_dsl::explain::explain;
use norsty_dsl::lint::lints;
use norsty_dsl::parse;

const GOLDEN: [&str; 5] = [
    include_str!("golden/pnf-trend.nrs"),
    include_str!("golden/catapult-trail.nrs"),
    include_str!("golden/count-exits.nrs"),
    include_str!("golden/book-facts.nrs"),
    include_str!("golden/two-charts.nrs"),
];

#[test]
fn pnf_trend_reads_as_english() {
    let text = explain(&parse(GOLDEN[0]).unwrap());
    assert_eq!(
        text,
        "pnf-trend (version 1) reads a P&F chart of 1% boxes, a 3-box reversal, drawn from closes. \
         It buys on a double, triple or multiple buy signal, if a bullish 45° support line stands. \
         It sells on a double, triple or multiple sell signal. \
         Its stop starts at one box below the bottom of the last O column. \
         It risks at most 0.5% of equity a trade and holds at most 3 symbols."
    );
}

#[test]
fn every_golden_program_explains_and_lints_clean() {
    for text in GOLDEN {
        let program = parse(text).unwrap();
        let english = explain(&program);
        assert!(english.starts_with(&program.name), "{english}");
        assert!(english.ends_with("symbols."), "{english}");
        assert!(lints(&program).is_empty(), "{}: {:?}", program.name, lints(&program));
    }
}

fn lint_messages(text: &str) -> Vec<String> {
    lints(&parse(text).unwrap()).into_iter().map(|l| l.message).collect()
}

#[test]
fn lints_name_what_can_never_fire() {
    let base = GOLDEN[0];
    let both = base
        .replace("(when (above-trend-line))", "(when (and (above-trend-line) (below-trend-line)))");
    assert!(
        lint_messages(&both).iter().any(|m| m.contains("never fires")),
        "{:?}",
        lint_messages(&both)
    );
    let negated = base.replace("(when (above-trend-line))", "(when (and (major) (not (major))))");
    assert!(lint_messages(&negated).iter().any(|m| m.contains("negation")));
    let self_compare = base.replace("(when (above-trend-line))", "(when (> (close) (close)))");
    assert!(lint_messages(&self_compare).iter().any(|m| m.contains("itself")));
    let semi_on_three = base.replace(
        "(pattern double triple multiple))\n    (when",
        "(pattern semi-catapult))\n    (when",
    );
    assert!(
        lint_messages(&semi_on_three).iter().any(|m| m.contains("semi-catapult")),
        "{:?}",
        lint_messages(&semi_on_three)
    );
    let double_on_one = base.replace("(reversal 3)", "(reversal 1)");
    assert!(lint_messages(&double_on_one).iter().any(|m| m.contains("double")));
    let stop_above = base.replace("(- (low (col O -1)) (boxes 1))", "(+ (close) (boxes 2))");
    assert!(lint_messages(&stop_above).iter().any(|m| m.contains("above the close")));
}
