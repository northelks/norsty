//! What a program costs over ten years of daily bars (plan C11): the golden programs, run
//! as a backtest runs them (the driver prepared with the bars), and the checker alone.
//! `cargo bench -p norsty_dsl`; numbers kept in `docs/bench/interpreter.md`.

use norsty_pnf::Bar;

fn main() {
    divan::main();
}

const BARS: usize = 2520;

fn bars() -> Vec<Bar> {
    norsty_sim::market::random_walk(7, BARS, 0.0003, 0.02)
}

const PROGRAMS: [(&str, &str); 5] = [
    ("pnf-trend", include_str!("../tests/golden/pnf-trend.nrs")),
    ("catapult-trail", include_str!("../tests/golden/catapult-trail.nrs")),
    ("count-exits", include_str!("../tests/golden/count-exits.nrs")),
    ("book-facts", include_str!("../tests/golden/book-facts.nrs")),
    ("two-charts", include_str!("../tests/golden/two-charts.nrs")),
];

#[divan::bench(args = ["pnf-trend", "catapult-trail", "count-exits", "book-facts", "two-charts"])]
fn run_ten_years(bencher: divan::Bencher, name: &str) {
    let text = PROGRAMS.iter().find(|(n, _)| *n == name).map_or("", |(_, t)| t);
    let bars = bars();
    bencher.bench(|| {
        let Ok(program) = norsty_dsl::compile(text) else { return 0 };
        norsty_strategy::run(program, divan::black_box(&bars)).map_or(0, |d| d.len())
    });
}

#[divan::bench]
fn check_every_golden_program() -> usize {
    PROGRAMS.iter().filter(|(_, text)| norsty_dsl::parse(divan::black_box(text)).is_ok()).count()
}
