//! The relative-strength conditions (plan N3, book ch. 7): a program declares its benchmark
//! with `(relative "SPY")` and reads the chart of its close over the benchmark's. They let
//! some entries through and stop others, read no later bar of either series, and never
//! hold when the runner gives no benchmark.

use norsty_dsl::compile;
use norsty_pnf::Bar;
use norsty_strategy::run;

fn program(when: &str) -> String {
    format!(
        "(strategy \"t\"
  (version 1)
  (chart (box-pct 1.0) (reversal 3) (method close))
  (relative \"SPY\")
  (entry long (on-column X) (when {when}))
  (exit (on-column O))
  (stop (initial (- (low (col O -1)) (boxes 1))))
  (risk (max-risk-pct 0.5) (max-positions 1)))"
    )
}

const CONDITIONS: [&str; 3] = ["(rs-buy)", "(rs-sell)", "(rs-rising)"];

fn walk(seed: u64) -> Vec<Bar> {
    norsty_sim::market::random_walk(seed, 1500, 0.0003, 0.02)
}

fn closes(bars: &[Bar]) -> Vec<f64> {
    bars.iter().map(|b| b.close).collect()
}

fn entries(text: &str, bars: &[Bar], benchmark: &[f64]) -> usize {
    let running = compile(text).unwrap().with_benchmark(benchmark.to_vec());
    run(running, bars).unwrap().iter().filter(|d| d.target > 0.0).count()
}

#[test]
fn each_lets_some_entries_through_and_stops_others() {
    let always = program("(major)").replace("(when (major))", "");
    for condition in CONDITIONS {
        let (mut with, mut without) = (0, 0);
        for seed in 1..12 {
            let (bars, benchmark) = (walk(seed), closes(&walk(seed + 1000)));
            with += entries(&program(condition), &bars, &benchmark);
            without += entries(&always, &bars, &benchmark);
        }
        assert!(with > 0, "{condition} never let an entry through");
        assert!(with < without, "{condition} stopped nothing: {with} of {without}");
    }
}

#[test]
fn none_reads_a_later_bar() {
    for condition in CONDITIONS {
        let text = program(condition);
        for seed in 1..5 {
            let (bars, benchmark) = (walk(seed), closes(&walk(seed + 1000)));
            let whole =
                run(compile(&text).unwrap().with_benchmark(benchmark.clone()), &bars).unwrap();
            for cut in [bars.len() / 3, bars.len() * 3 / 4] {
                // The benchmark's later bars are there too: only the program's bars are cut.
                let part =
                    run(compile(&text).unwrap().with_benchmark(benchmark.clone()), &bars[..cut])
                        .unwrap();
                let before: Vec<_> = whole.iter().copied().filter(|d| d.bar < cut).collect();
                assert_eq!(before, part, "{condition}, seed {seed}, cut {cut}");
            }
        }
    }
}

#[test]
fn without_a_benchmark_they_never_hold() {
    let bars = walk(3);
    let none = run(compile(&program("(rs-buy)")).unwrap(), &bars).unwrap();
    assert!(none.iter().all(|d| d.target <= 0.0));
}

#[test]
fn the_checker_wants_one_benchmark_declared_first() {
    let undeclared = program("(rs-buy)").replace("  (relative \"SPY\")\n", "");
    for (bad, says) in [
        (undeclared, "with no benchmark"),
        (program("(rs-buy)").replace("\"SPY\"", "spy"), "benchmark's ticker"),
        (
            program("(rs-buy)")
                .replace("(relative \"SPY\")", "(relative \"SPY\") (relative \"QQQ\")"),
            "a second benchmark",
        ),
        (program("(rs-buy 2)"), "parts"),
    ] {
        let errors = norsty_dsl::parse(&bad).unwrap_err();
        let text = format!("{errors:?}");
        assert!(text.contains(says), "{bad}: {text}");
    }
}

#[test]
fn a_benchmark_changes_the_identity_and_reads_in_english() {
    let with = norsty_dsl::parse(&program("(rs-buy)")).unwrap();
    assert_eq!(with.relative.as_deref(), Some("SPY"));
    let english = norsty_dsl::explain::explain(&with);
    assert!(english.contains("against SPY"), "{english}");
    let other = norsty_dsl::parse(&program("(rs-buy)").replace("\"SPY\"", "\"QQQ\"")).unwrap();
    assert_ne!(norsty_dsl::identity::identity(&with), norsty_dsl::identity::identity(&other));
}
