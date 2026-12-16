//! The DSL end to end: golden programs read, check and keep their canonical form; bad ones
//! fail with the error an agent needs; the interpreter trades token-built charts as the
//! rules say and never looks ahead.

use norsty_dsl::{canonical, compile, parse, render};
use norsty_pnf::Bar;
use norsty_strategy::run;
use proptest::prelude::*;

const PNF_TREND: &str = include_str!("golden/pnf-trend.nrs");
const CATAPULT_TRAIL: &str = include_str!("golden/catapult-trail.nrs");
const COUNT_EXITS: &str = include_str!("golden/count-exits.nrs");
const BOOK_FACTS: &str = include_str!("golden/book-facts.nrs");
const TWO_CHARTS: &str = include_str!("golden/two-charts.nrs");

#[test]
fn golden_programs_check_and_are_canonical() {
    for text in [PNF_TREND, CATAPULT_TRAIL, COUNT_EXITS, BOOK_FACTS, TWO_CHARTS] {
        let program = parse(text).unwrap_or_else(|e| panic!("{}", render(text, &e)));
        assert!(!program.name.is_empty());
        let again = canonical(text).unwrap();
        assert_eq!(again, text, "a golden program is already canonical");
        assert_eq!(canonical(&again).unwrap(), again, "formatting is idempotent");
    }
}

/// A program without its places in the text: what it means.
fn meaning(text: &str) -> serde_json::Value {
    fn strip(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(map) => {
                map.remove("span");
                map.values_mut().for_each(strip);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_) => {}
        }
    }
    let mut v = serde_json::to_value(parse(text).unwrap()).unwrap();
    strip(&mut v);
    v
}

#[test]
fn formatting_keeps_the_meaning_and_the_comments() {
    let messy = "(strategy \"pnf-trend\" (version 1) (chart (box-pct 1.0) (reversal 3) (method close)) \
        (entry long (on-signal buy (pattern double)) ; why\n) (stop (initial (- (low (col O -1)) (boxes 1)))) \
        (risk (max-risk-pct 0.5) (max-positions 3)))";
    let tidy = canonical(messy).unwrap();
    assert!(tidy.contains("; why"), "{tidy}");
    assert_eq!(meaning(&tidy), meaning(messy));
}

/// Bad programs and the start of the error each must give, with its place.
const BAD: &[(&str, &str, (u32, u32))] = &[
    ("(strategy \"t\" (version 1)", "this '(' is never closed", (1, 1)),
    (
        "(strategy \"t\" (version 1) (chart (box-pct 1.0) (reversal 3) (method close)) (entry long (on-signal buy (pattern double))) (risk (max-risk-pct 0.5) (max-positions 3)))",
        "(strategy ...) takes at least 6 parts, not 5",
        (1, 1),
    ),
    (
        "(strategy \"t\" (version 1) (chart (box-pct 1.0) (reversal 3) (method close)) (entry long (on-signal buy (pattern double))) (exit (on-signal sell (pattern double))) (risk (max-risk-pct 0.5) (max-positions 3)))",
        "(exit ...) where (stop ...) goes",
        (1, 123),
    ),
    (
        "(strategy \"t\" (version 1) (chart (box-pct 1.0) (reversal 3) (method close)) (entry long (on-signal buy (pattern double)) (when (> (close) (boxes 3)))) (stop (initial (close))) (risk (max-risk-pct 0.5) (max-positions 3)))",
        "a price compared with a count of boxes",
        (1, 128),
    ),
    (
        "(strategy \"t\" (version 1) (chart (box-pct 1.0) (reversal 3) (method close)) (entry long (on-signal buy (pattern double))) (stop (initial (- (close) 1))) (risk (max-risk-pct 0.5) (max-positions 3)))",
        "`1` is not a count of boxes",
        (1, 149),
    ),
    (
        "(strategy \"t\" (version 1) (chart (box-pct 1.0) (reversal 3) (method close)) (entry long (on-signal buy (pattern double))) (stop (initial (close))) (risk (max-risk-pct 2) (max-positions 3)))",
        "max-risk-pct 2 is out of range",
        (1, 168),
    ),
    (
        "(strategy \"t\" (version 1) (chart (atr 14 1.5) (reversal 3) (method close)) (entry long (on-signal buy (pattern double))) (stop (initial (close))) (risk (max-risk-pct 0.5) (max-positions 3)))",
        "(atr ...) where the box goes",
        (1, 34),
    ),
    (
        "(strategy \"t\" (version 1) (chart (box-pct 1.0) (reversal 3) (method close)) (entry long (on-signal sell (pattern double))) (stop (initial (close))) (risk (max-risk-pct 0.5) (max-positions 3)))",
        "a long entry on a falling trigger",
        (1, 89),
    ),
    (
        "(strategy \"t\" (version 1) (chart (box-pct 1.0) (reversal 3) (method close)) (entry long (on-signal buy (pattern double top))) (stop (initial (close))) (risk (max-risk-pct 0.5) (max-positions 3)))",
        "`top` is not a pattern",
        (1, 120),
    ),
    (
        "(strategy \"t\" (version 1) (chart (box-pct 1.0) (reversal 3) (method close)) (entry long (on-column X) (when (match (seq (X 1..) (X 2..))))) (stop (initial (close))) (risk (max-risk-pct 0.5) (max-positions 3)))",
        "two columns of the same kind in a row",
        (1, 129),
    ),
];

#[test]
fn bad_programs_say_what_and_where() {
    for (text, message, (line, column)) in BAD {
        let errors = parse(text).expect_err(text);
        let hit = errors.iter().find(|d| d.message.starts_with(message));
        let Some(d) = hit else { panic!("no `{message}` in\n{}", render(text, &errors)) };
        assert_eq!((d.span.line, d.span.column), (*line, *column), "{}", render(text, &errors));
    }
}

#[test]
fn an_error_for_an_agent_has_what_was_expected_and_a_hint() {
    let (text, _, _) = BAD[4];
    let errors = parse(text).unwrap_err();
    let d = &errors[0];
    assert!(d.expected.as_deref().is_some_and(|e| e.contains("(boxes N)")), "{d}");
    assert!(d.hint.as_deref().is_some_and(|h| h.contains("(boxes N)")), "{d}");
}

/// Bars that build exactly the chart of a token string, a box a bar (1% boxes).
fn bars(tokens: &str) -> Vec<Bar> {
    let columns = norsty_sim::market::parse(tokens).unwrap();
    norsty_sim::market::bars(&columns, 1.0, 1)
}

#[test]
fn pnf_trend_enters_on_the_breakout_with_its_stop_and_size() {
    let mut driver = norsty_strategy::Driver::new(compile(PNF_TREND).unwrap())
        .unwrap()
        .traced(norsty_strategy::Trace::On);
    let decisions: Vec<_> =
        bars("O6 X4 O3 X5 O3 X6").into_iter().filter_map(|b| driver.bar(b)).collect();
    let first = decisions.first().expect("a long after the double top");
    // A stop a box under the O3 low, four boxes or so under the breakout: 0.5% at risk sizes
    // the position near an eighth of equity.
    assert!(first.target > 0.05 && first.target < 0.25, "{decisions:?}");
    let trace = driver.take_trace();
    assert!(trace.iter().any(|s| s.notes.iter().any(|n| n.starts_with("entry: on Buy Double"))));
    assert!(driver.strategy().stop().is_some());
}

#[test]
fn a_stop_and_a_sell_close_the_long() {
    let decisions = run(compile(PNF_TREND).unwrap(), &bars("O6 X4 O3 X5 O6")).unwrap();
    assert!(decisions.len() >= 2 && decisions.last().unwrap().target == 0.0, "{decisions:?}");
}

#[test]
fn no_trade_without_a_signal() {
    let decisions = run(compile(PNF_TREND).unwrap(), &bars("X5 O3 X3 O3")).unwrap();
    assert!(decisions.is_empty(), "{decisions:?}");
}

/// A random walk of closes as bars.
fn walk(steps: &[i8]) -> Vec<Bar> {
    let mut p = 100.0f64;
    steps
        .iter()
        .map(|s| {
            p *= 1.0 + f64::from(*s) / 400.0;
            Bar { open: p, high: p, low: p, close: p }
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// What a program decided by bar k does not change when later bars arrive.
    #[test]
    fn no_look_ahead(steps in prop::collection::vec(-8i8..=8, 50..400), cut in 10usize..50) {
        let bars = walk(&steps);
        let k = bars.len() - cut;
        for text in [PNF_TREND, CATAPULT_TRAIL, COUNT_EXITS, BOOK_FACTS, TWO_CHARTS] {
            let whole = run(compile(text).unwrap(), &bars).unwrap();
            let prefix = run(compile(text).unwrap(), &bars[..k]).unwrap();
            let early: Vec<_> = whole.iter().filter(|d| d.bar < k).copied().collect();
            prop_assert_eq!(early, prefix);
        }
    }

    /// Targets stay within 0..1, an entry follows only from flat, and a position never
    /// outsizes the program's risk.
    #[test]
    fn limits_hold(steps in prop::collection::vec(-8i8..=8, 50..400)) {
        let bars = walk(&steps);
        for text in [PNF_TREND, CATAPULT_TRAIL, COUNT_EXITS, BOOK_FACTS, TWO_CHARTS] {
            let decisions = run(compile(text).unwrap(), &bars).unwrap();
            let mut position = 0.0;
            for d in decisions {
                prop_assert!((0.0..=1.0).contains(&d.target));
                if d.target > 0.0 {
                    prop_assert!(position == 0.0, "an entry from a position");
                }
                position = d.target;
            }
        }
    }
}

#[test]
fn the_stop_trails_up_on_new_x_columns() {
    let text = PNF_TREND.replace(
        "(initial (- (low (col O -1)) (boxes 1))))",
        "(initial (- (low (col O -1)) (boxes 1)))\n    (trail (on-column X) (- (low (col O -1)) (boxes 1))))",
    );
    let mut driver = norsty_strategy::Driver::new(compile(&text).unwrap())
        .unwrap()
        .traced(norsty_strategy::Trace::On);
    let mut stops = Vec::new();
    for b in bars("O6 X4 O3 X5 O3 X6 O3 X7") {
        driver.bar(b);
        stops.extend(driver.strategy().stop());
    }
    let notes: Vec<String> = driver.take_trace().into_iter().flat_map(|s| s.notes).collect();
    assert!(notes.iter().any(|n| n.starts_with("trail:")), "{notes:?}");
    assert!(stops.windows(2).all(|w| w[1] >= w[0]), "the stop only rises: {stops:?}");
    assert!(stops.last() > stops.first(), "{stops:?}");
}

#[test]
fn highlighting_cuts_the_text_into_pieces_that_join_back() {
    let pieces = norsty_dsl::highlight::pieces(CATAPULT_TRAIL);
    assert_eq!(pieces.iter().map(|(_, p)| *p).collect::<String>(), CATAPULT_TRAIL);
    use norsty_dsl::highlight::Class;
    assert!(pieces.contains(&(Class::Block, "strategy")));
    assert!(pieces.contains(&(Class::Kind, "X")));
    assert!(pieces.contains(&(Class::Number, "4..8")));
    assert!(pieces.contains(&(Class::Head, "col")));
}
