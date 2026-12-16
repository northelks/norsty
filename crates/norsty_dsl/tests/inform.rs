//! Informing charts (plan N4): declared, named, read by conditions, honest in time.

use norsty_dsl::{compile, parse};
use norsty_pnf::Bar;
use norsty_strategy::run;

const TWO: &str = include_str!("golden/two-charts.nrs");
const TREND: &str = include_str!("golden/pnf-trend.nrs");

fn walk(seed: u64) -> Vec<Bar> {
    norsty_sim::market::random_walk(seed, 800, 0.0004, 0.02)
}

#[test]
fn a_program_without_informing_charts_keeps_its_identity() {
    let program = parse(TREND).unwrap();
    assert_eq!(
        norsty_dsl::identity::identity(&program),
        "0ed9f488c096b9896f2fcb3ebbfe9b30d4281bf7934ce4e0ba59fe3dbd582c69"
    );
}

#[test]
fn the_names_of_informing_charts_are_not_the_identity() {
    let renamed = TWO.replace("\"fine\"", "\"short\"");
    let id = |t: &str| norsty_dsl::identity::identity(&parse(t).unwrap());
    assert_eq!(id(TWO), id(&renamed));
    let redrawn = TWO.replace("(inform \"fine\" (box-pct 1.0)", "(inform \"fine\" (box-pct 0.5)");
    assert_ne!(id(TWO), id(&redrawn));
}

#[test]
fn a_condition_names_a_declared_chart() {
    let unknown = TWO.replace("(trend-up \"fine\")", "(trend-up \"coarse\")");
    let errors = parse(&unknown).unwrap_err();
    assert!(
        errors.iter().any(|e| e.message.contains("no informing chart named \"coarse\"")),
        "{errors:?}"
    );
    let twice = TWO.replace(
        "(inform \"fine\" (box-pct 1.0) (reversal 3) (method close))",
        "(inform \"fine\" (box-pct 1.0) (reversal 3) (method close))\n  (inform \"fine\" (box-pct 0.5) (reversal 3) (method close))",
    );
    assert!(
        parse(&twice).unwrap_err().iter().any(|e| e.message.contains("second informing chart"))
    );
}

/// An informing chart that is the trading chart itself agrees with the trading chart's own
/// line at every bar: the program with `(trend-up "same")` decides as the one with
/// `(above-trend-line)`.
#[test]
fn an_informing_copy_of_the_chart_reads_as_the_chart() {
    let own = TREND.replace("(when (above-trend-line))", "(when (trend-up \"same\"))").replace(
        "(entry long",
        "(inform \"same\" (box-pct 1.0) (reversal 3) (method close))\n  (entry long",
    );
    for seed in 1..20 {
        let bars = walk(seed);
        let a = run(compile(TREND).unwrap(), &bars).unwrap();
        let b = run(compile(&own).unwrap(), &bars).unwrap();
        assert_eq!(a, b, "seed {seed}");
    }
}

/// What a program decides up to a bar does not change when later bars come: the informing
/// chart reads only bars closed by then.
#[test]
fn informing_charts_are_honest_in_time() {
    for seed in 1..10 {
        let bars = walk(seed);
        let whole = run(compile(TWO).unwrap(), &bars).unwrap();
        let cut = bars.len() / 2;
        let half = run(compile(TWO).unwrap(), &bars[..cut]).unwrap();
        let before: Vec<_> = whole.into_iter().filter(|d| d.bar < cut).collect();
        assert_eq!(before, half, "seed {seed}");
    }
}

#[test]
fn the_informing_chart_changes_decisions() {
    let plain = TWO
        .replace(" (trend-up \"fine\")", "")
        .replace("(and (above-trend-line))", "(above-trend-line)");
    let differs = (1..30).any(|seed| {
        let bars = walk(seed);
        run(compile(TWO).unwrap(), &bars).unwrap() != run(compile(&plain).unwrap(), &bars).unwrap()
    });
    assert!(differs, "the informing chart never mattered");
}

#[test]
fn explain_and_lint_know_informing_charts() {
    let program = parse(TWO).unwrap();
    let english = norsty_dsl::explain::explain(&program);
    assert!(
        english.contains("It also draws \"fine\", an informing chart of 1% boxes"),
        "{english}"
    );
    assert!(
        english.contains("the informing chart \"fine\" stands on a bullish 45° line"),
        "{english}"
    );
    assert!(norsty_dsl::lint::lints(&program).is_empty());
    let never = TWO.replace("(trend-up \"fine\")", "(trend-up \"fine\") (trend-down \"fine\")");
    let lints = norsty_dsl::lint::lints(&parse(&never).unwrap());
    assert!(lints.iter().any(|l| l.message.contains("bullish and a bearish")), "{lints:?}");
}
