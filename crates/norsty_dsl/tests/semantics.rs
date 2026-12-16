//! What each part of the language means, held where mutation testing (plan C9) found the
//! tests silent: conditions block entries, comparisons compare the right way, a box moves a
//! price by one box, the checker refuses what it must.

use norsty_dsl::ast::Cmp;
use norsty_dsl::{parse, render};
use norsty_pnf::Bar;
use norsty_strategy::{Driver, Trace};

fn bar(c: f64) -> Bar {
    Bar { open: c, high: c, low: c, close: c }
}

/// A program on 1-point boxes, 3-box reversal, entering on any basic buy `when`, with no
/// exit but the stop a box under the last O.
fn program(when: &str) -> String {
    format!(
        r#"(strategy "t"
  (version 1)
  (chart (box-points 1.0) (reversal 3) (method close))
  (entry long (on-signal buy (pattern double triple multiple)) {when})
  (stop (initial (- (low (col O -1)) (boxes 1))))
  (risk (max-risk-pct 1.0) (max-positions 1)))"#
    )
}

/// The targets the program asks for on `closes`, and the driver's notes.
fn run(text: &str, closes: &[f64]) -> (Vec<(usize, f64)>, Vec<String>) {
    let running = norsty_dsl::compile(text).unwrap_or_else(|e| panic!("{}", render(text, &e)));
    let mut driver = Driver::new(running).unwrap().traced(Trace::On);
    let decisions: Vec<(usize, f64)> =
        closes.iter().filter_map(|c| driver.bar(bar(*c))).map(|d| (d.bar, d.target)).collect();
    let notes = driver.take_trace().into_iter().flat_map(|s| s.notes).collect();
    (decisions, notes)
}

/// X 10..15, O 15..12, X 13..16: a double-top buy at 16 at bar 3, the stop at 11.
const DOUBLE_TOP: [f64; 4] = [10.0, 15.0, 12.0, 16.0];

#[test]
fn a_condition_that_does_not_hold_blocks_the_entry() {
    let (free, _) = run(&program(""), &DOUBLE_TOP);
    assert_eq!(free.len(), 1, "{free:?}");
    // The close (16) is above the earlier X's top (15): the entry stands.
    let (above, _) = run(&program("(when (> (close) (high (col X -2))))"), &DOUBLE_TOP);
    assert_eq!(above, free);
    // Its negation and the reverse comparison block it.
    let (not, _) = run(&program("(when (not (> (close) (high (col X -2)))))"), &DOUBLE_TOP);
    assert!(not.is_empty(), "{not:?}");
    let (below, _) = run(&program("(when (< (close) (high (col X -2))))"), &DOUBLE_TOP);
    assert!(below.is_empty(), "{below:?}");
    // `or` needs one side, `and` both.
    let (or, _) = run(
        &program("(when (or (< (close) (high (col X -2))) (> (close) (high (col X -2)))))"),
        &DOUBLE_TOP,
    );
    assert_eq!(or, free);
    let (and, _) = run(
        &program("(when (and (< (close) (high (col X -2))) (> (close) (high (col X -2)))))"),
        &DOUBLE_TOP,
    );
    assert!(and.is_empty());
}

#[test]
fn box_counts_and_column_lengths_compare() {
    // At the buy the columns are X 10..15, O 14..12 (three boxes), X 13..16 (four).
    let (four, _) = run(&program("(when (= (len (col X -1)) (boxes 4)))"), &DOUBLE_TOP);
    assert_eq!(four.len(), 1, "{four:?}");
    let (five, _) = run(&program("(when (>= (len (col X -1)) (boxes 5)))"), &DOUBLE_TOP);
    assert!(five.is_empty());
    let (seq, _) = run(&program("(when (match (seq (O 3..3) (X 4..4))))"), &DOUBLE_TOP);
    assert_eq!(seq.len(), 1, "{seq:?}");
    let (short, _) = run(&program("(when (match (seq (O 4..) (X 4..))))"), &DOUBLE_TOP);
    assert!(short.is_empty());
}

/// The stop a box under the last O's low (12) is 11: at 16, 5 points of risk, so 1% of
/// equity at risk is a size of 16/5 %; with 2 boxes under it the size is 16/6 %.
#[test]
fn a_box_moves_a_price_by_one_box() {
    let (one, notes) = run(&program(""), &DOUBLE_TOP);
    assert!((one[0].1 - 0.01 * 16.0 / 5.0).abs() < 1e-9, "{one:?} {notes:?}");
    assert!(notes.iter().any(|n| n.contains("stop 11.0000")), "{notes:?}");
    let two = run(&program("").replace("(boxes 1)", "(boxes 2)"), &DOUBLE_TOP).0;
    assert!((two[0].1 - 0.01 * 16.0 / 6.0).abs() < 1e-9, "{two:?}");
}

#[test]
fn comparisons_hold_as_written() {
    let table = [
        (Cmp::Gt, [false, false, true]),
        (Cmp::Lt, [true, false, false]),
        (Cmp::Ge, [false, true, true]),
        (Cmp::Le, [true, true, false]),
        (Cmp::Eq, [false, true, false]),
    ];
    for (cmp, expected) in table {
        let got = [cmp.holds(1, 2), cmp.holds(2, 2), cmp.holds(3, 2)];
        assert_eq!(got, expected, "{cmp:?}");
    }
}

/// What the checker must refuse, by the start of its message.
#[test]
fn the_checker_refuses_bad_parts() {
    let refuse = |text: &str, wants: &str| {
        let errors = parse(text).expect_err(text);
        let all = render(text, &errors);
        assert!(all.contains(wants), "wanted '{wants}' in:\n{all}");
    };
    let good = program("");
    assert!(parse(&good).is_ok());
    refuse(&good.replace("\"t\"", "\"Bad Name\""), "name");
    refuse(&good.replace("(version 1)", "(version 0)"), "version");
    refuse(&good.replace("(reversal 3)", "(reversal 9)"), "reversal");
    refuse(&good.replace("(box-points 1.0)", "(box-points 0)"), "box");
    refuse(&good.replace("(pattern double triple multiple)", "(pattern double double)"), "double");
    refuse(&program("(when (match (seq (X 0..2))))"), "range");
    refuse(&program("(when (match (seq (X 5..3))))"), "range");
    for op in [">", "<", ">=", "<=", "="] {
        assert!(
            parse(&program(&format!("(when ({op} (close) (high (col X -2))))"))).is_ok(),
            "{op}"
        );
    }
    refuse(&program("(when (!= (close) (high (col X -2))))"), "!=");
}

#[test]
fn render_points_at_the_line_of_the_error() {
    let text = "(strategy \"t\"\n  (version 0))";
    let errors = parse(text).unwrap_err();
    let out = render(text, &errors);
    assert!(out.starts_with("error:"), "{out}");
    assert!(out.contains("|"), "{out}");
}

/// A program with one of the exits of plan N2 and the entry of `program`.
fn with_exit(exit: &str, when: &str) -> String {
    program(when).replace("  (stop", &format!("  (exit {exit})\n  (stop"))
}

/// The bars after the double-top buy of [`DOUBLE_TOP`]: up, small pullbacks, up again.
fn after_the_buy() -> Vec<f64> {
    let mut closes = DOUBLE_TOP.to_vec();
    closes.extend([17.0, 18.0, 15.0, 19.0, 20.0, 17.0, 21.0, 22.0, 19.0, 23.0, 24.0, 25.0, 26.0]);
    closes
}

#[test]
fn after_columns_exits_once_that_many_columns_started() {
    let (decisions, notes) = run(&with_exit("(after-columns 2)", ""), &after_the_buy());
    assert!(decisions.len() >= 2, "{decisions:?} {notes:?}");
    assert_eq!(decisions[1].1, 0.0);
    assert!(notes.iter().any(|n| n.contains("2 columns since the entry")), "{notes:?}");
}

#[test]
fn on_target_exits_at_the_count_s_target() {
    // Down to 10, a first move up of five boxes (11..15), a pullback to 12: an upside count
    // from 10 of 5 x 3 boxes, target 25. The double top at 16 enters; the rise reaches 25.
    let closes = [20.0, 10.0, 15.0, 12.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0];
    let (decisions, notes) = run(&with_exit("(on-target)", ""), &closes);
    assert_eq!(decisions.len(), 2, "{decisions:?} {notes:?}");
    assert_eq!(decisions[1], (9, 0.0));
    assert!(notes.iter().any(|n| n.contains("reached the count's target 25.0000")), "{notes:?}");
    // Without a count open at entry there is no target, and the exit never fires.
    let (_, notes) = run(&with_exit("(on-target)", ""), &DOUBLE_TOP);
    assert!(!notes.iter().any(|n| n.contains("target")), "{notes:?}");
}

#[test]
fn on_line_break_exits_when_the_support_breaks() {
    let mut closes: Vec<f64> = vec![30.0, 10.0, 15.0, 12.0, 17.0, 14.0, 19.0, 16.0, 21.0];
    closes.extend([18.0, 12.0, 8.0]);
    let text = with_exit("(on-line-break)", "(when (above-trend-line))");
    let (decisions, notes) = run(&text, &closes);
    assert!(!decisions.is_empty(), "{notes:?}");
    assert!(
        notes
            .iter()
            .any(|n| n.contains("45° line standing at entry broke") || n.starts_with("stop")),
        "{notes:?}"
    );
}

#[test]
fn min_reward_risk_filters_the_entry() {
    let closes = after_the_buy();
    let (any, _) = run(&program(""), &closes);
    let (strict, _) = run(&program("(when (min-reward-risk 100))"), &closes);
    assert!(strict.len() < any.len() || any.is_empty(), "{strict:?} {any:?}");
    assert!(strict.is_empty(), "no count pays a hundred times its risk: {strict:?}");
}

#[test]
fn the_checker_keeps_the_new_parts_in_their_place() {
    let refuse = |text: &str, wants: &str| {
        let errors = parse(text).expect_err(text);
        assert!(render(text, &errors).contains(wants), "{}", render(text, &errors));
    };
    let entry_on_target =
        program("").replace("(on-signal buy (pattern double triple multiple))", "(on-target)");
    refuse(&entry_on_target, "entry");
    refuse(&with_exit("(after-columns 0)", ""), "columns");
    refuse(&program("(when (min-reward-risk 0))"), "reward");
    assert!(parse(&with_exit("(on-line-break)", "(when (min-reward-risk 2))")).is_ok());
}

#[test]
fn major_and_level_held_read_the_triggering_signal() {
    // Tops at 15, 15, then 16: a triple top, its level held twice, nothing left above it.
    let triple = [10.0, 15.0, 12.0, 15.0, 12.0, 16.0];
    assert_eq!(run(&program("(when (major))"), &triple).0.len(), 1);
    assert_eq!(run(&program("(when (level-held 2))"), &triple).0.len(), 1);
    assert!(run(&program("(when (level-held 3))"), &triple).0.is_empty());
    // An old top at 20 still above the double top at 16: minor.
    let under = [10.0, 20.0, 12.0, 15.0, 12.0, 16.0];
    let (minor, notes) = run(&program("(when (major))"), &under);
    assert!(minor.is_empty(), "{minor:?} {notes:?}");
    assert_eq!(run(&program(""), &under).0.len(), 1, "the plain entry takes it");
}

#[test]
fn fulcrum_enters_only_out_of_a_fulcrum() {
    let one_box = |when: &str| {
        program(when)
            .replace("(reversal 3)", "(reversal 1)")
            .replace("(pattern double triple multiple)", "(pattern semi-catapult)")
    };
    // Down from 30 into short swings at 20..24, the low tested again, out above 24.
    let fulcrum =
        [10.0, 30.0, 20.0, 22.0, 20.0, 22.0, 21.0, 24.0, 21.0, 20.0, 22.0, 20.0, 23.0, 26.0];
    let (plain, _) = run(&one_box(""), &fulcrum);
    let (only, notes) = run(&one_box("(when (fulcrum))"), &fulcrum);
    assert!(!plain.is_empty());
    assert_eq!(only.len(), 1, "{only:?} {notes:?}");
    assert!(
        only[0].0 >= plain[0].0,
        "the fulcrum's catapult is no earlier than the first breakout"
    );
}

#[test]
fn thresholds_that_nothing_reaches_block_the_entry() {
    let closes = after_the_buy();
    assert!(!run(&program(""), &closes).0.is_empty());
    assert!(run(&program("(when (line-strength 100))"), &closes).0.is_empty());
    assert!(
        run(&program("(when (counter-hit-rate 1.0))"), &DOUBLE_TOP).0.is_empty(),
        "no count decided yet"
    );
    for text in
        ["(when (parabolic-up))", "(when (counter-hit-rate 0.5))", "(when (line-strength 2))"]
    {
        assert!(parse(&program(text)).is_ok(), "{text}");
    }
    let errors = parse(&program("(when (counter-hit-rate 2))")).unwrap_err();
    assert!(render(&program("(when (counter-hit-rate 2))"), &errors).contains("share"));
}

/// On a steady rise with pullbacks the parabolic stands up; entries happen with it.
#[test]
fn parabolic_up_lets_a_rising_chart_trade() {
    // Up six boxes, back four, again and again: every swing a higher top.
    let rising: Vec<f64> = (0..60u32)
        .map(|i| 20.0 + f64::from(i / 2) * 2.0 + if i % 2 == 1 { 6.0 } else { 0.0 })
        .collect();
    let (plain, _) = run(&program(""), &rising);
    assert!(!plain.is_empty(), "no entry at all on {rising:?}");
    let (with, _) = run(&program("(when (parabolic-up))"), &rising);
    assert!(!with.is_empty(), "no entry on a rising chart");
}

/// Down to 10, a first move to 15, a pullback to 12: an upside count from 10, target 25,
/// entry 16, first stop 11: it pays (25 - 16) / (16 - 11) = 1.8 times its risk.
const COUNTED: [f64; 5] = [20.0, 10.0, 15.0, 12.0, 16.0];

#[test]
fn min_reward_risk_reads_the_count_exactly() {
    assert_eq!(run(&program("(when (min-reward-risk 1.8))"), &COUNTED).0.len(), 1);
    assert!(run(&program("(when (min-reward-risk 1.81))"), &COUNTED).0.is_empty());
}

#[test]
fn the_running_program_tells_the_driver_its_stop_and_name() {
    use norsty_strategy::Strategy as _;
    let running = norsty_dsl::compile(&program("")).unwrap();
    let mut driver = Driver::new(running).unwrap();
    assert_eq!(driver.strategy().name(), "t");
    for close in DOUBLE_TOP {
        driver.bar(bar(close));
    }
    assert_eq!(driver.strategy().stop(), Some(11.0));
    // A fall through the stop closes the position, and there is no stop any more.
    driver.bar(bar(9.0));
    assert_eq!(driver.strategy().stop(), None);
}
