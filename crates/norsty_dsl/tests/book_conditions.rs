//! The book's overlay conditions (plan N3): each lets some entries through and stops
//! others on random markets, and none reads a later bar.

use norsty_dsl::compile;
use norsty_pnf::Bar;
use norsty_strategy::run;

fn program(when: &str) -> String {
    format!(
        "(strategy \"t\"
  (version 1)
  (chart (box-pct 1.0) (reversal 3) (method close))
  (entry long (on-column X) (when {when}))
  (exit (on-column O))
  (stop (initial (- (low (col O -1)) (boxes 1))))
  (risk (max-risk-pct 0.5) (max-positions 1)))"
    )
}

const CONDITIONS: [&str; 5] = [
    "(averages-up 3 10)",
    "(squeeze)",
    "(count-cluster 3.0)",
    "(low-risk)",
    "(not (averages-up 3 10))",
];

fn walk(seed: u64) -> Vec<Bar> {
    norsty_sim::market::random_walk(seed, 1500, 0.0003, 0.02)
}

fn entries(text: &str, bars: &[Bar]) -> usize {
    run(compile(text).unwrap(), bars).unwrap().iter().filter(|d| d.target > 0.0).count()
}

#[test]
fn each_condition_lets_some_entries_through_and_stops_others() {
    let always = program("(major)").replace("(when (major))", "");
    for condition in CONDITIONS {
        let (mut with, mut without) = (0, 0);
        for seed in 1..12 {
            let bars = walk(seed);
            with += entries(&program(condition), &bars);
            without += entries(&always, &bars);
        }
        assert!(with > 0, "{condition} never let an entry through");
        assert!(with < without, "{condition} stopped nothing: {with} of {without}");
    }
}

#[test]
fn no_condition_reads_a_later_bar() {
    for condition in CONDITIONS {
        let text = program(condition);
        for seed in 1..6 {
            let bars = walk(seed);
            let whole = run(compile(&text).unwrap(), &bars).unwrap();
            for cut in [bars.len() / 3, bars.len() / 2, bars.len() * 3 / 4] {
                let part = run(compile(&text).unwrap(), &bars[..cut]).unwrap();
                let before: Vec<_> = whole.iter().copied().filter(|d| d.bar < cut).collect();
                assert_eq!(before, part, "{condition}, seed {seed}, cut {cut}");
            }
        }
    }
}

#[test]
fn the_checker_keeps_their_numbers_in_range() {
    for (bad, says) in [
        ("(averages-up 10 3)", "more columns than the fast one"),
        ("(averages-up 0 10)", "out of range"),
        ("(count-cluster 50)", "out of range"),
        ("(squeeze 3)", "parts"),
    ] {
        let errors = norsty_dsl::parse(&program(bad)).unwrap_err();
        let text = format!("{errors:?}");
        assert!(text.contains(says), "{bad}: {text}");
    }
}
