# P&F speed: ten years of daily bars

`crates/norsty_backtest/benches/pnf_speed.rs`: one symbol, 2520 bars of a seeded random walk,
1% x 3 close-only on a log scale. Apple M2, rustc 1.100.0, release, 2026-12-16. Medians.

| Benchmark | Before C8 | After C8 | What it does |
|---|---|---|---|
| `build_ten_years` | 102.6 µs | 99.3 µs | the chart built in one go |
| `live_ten_years` | 93.6 µs | 203.9 µs | the chart kept bar by bar (`Live`); it now keeps its chart up to date each bar |
| `read_ten_years` | 132.4 µs | 132.1 µs | events, main lines and counts of the whole chart |
| `facts_ten_years_whole` | 192.2 µs | 192.2 µs | the fact log of the whole chart |
| `facts_ten_years_live` | 39.15 ms | 31.44 ms | the fact log kept bar by bar (`LiveFacts`): recomputed on every bar that filled a box |
| `drive_ten_years` | 14.07 ms | 0.65 ms | a strategy driven bar by bar (`norsty_strategy::run`): the driver reads the prepared log and `Live`'s kept chart instead of finding the events and copying the chart each bar |

The live fact log stays O(n²): it is for live bars, one at a time, where 12 µs a bar does not
matter; runs over known history prepare the driver and pay the whole-chart log once.
Next comparisons: after N1 (the interpreter on the log) and Q (search).
