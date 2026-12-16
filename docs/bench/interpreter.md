# Norsty Lisp: what a program costs

`crates/norsty_dsl/benches/interpreter.rs`: each golden program of `crates/norsty_dsl/tests/golden/`
run over ten years of daily bars (2520 bars of a seeded random walk) as a backtest runs it,
the driver prepared with the bars; and the checker over all of them. Apple M2, release,
2026-12-16, with a mutation run in the background, so fastest times are the fair ones.

| Benchmark | Fastest | What it does |
|---|---|---|
| `check_every_golden_program` | 38 µs | parse and check five programs |
| `run_ten_years` pnf-trend | 1.58 ms | basic signals above the main line |
| `run_ten_years` count-exits | 1.58 ms | exits at the count's target, after N columns, on the line's break |
| `run_ten_years` book-facts | 1.48 ms | level held, major, fulcrum, line strength, the counter's record |
| `run_ten_years` catapult-trail | 2.67 ms | a trailing stop on new X columns |
| `run_ten_years` two-charts | 2.15 ms | a 2% chart informed by a 1% one |

`two-charts` first took about 170 ms: its informing chart found its facts again on every bar
that filled a box. `LiveFacts::prepare`, called through `Strategy::prepare` when the driver
knows the bars, finds them once; a bar that differs from the one told falls back to bar by
bar, as the driver itself does.
