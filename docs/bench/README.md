# Benchmark baselines

The numbers the code's speed is compared against before and after a change that should move
it (plan C11). Each file names its benchmark, the machine, the toolchain and the date;
`cargo bench -p norsty_backtest` and `-p norsty_search` rerun them (divan, median of 100 samples).

| File | What |
|---|---|
| [pnf_speed.md](pnf_speed.md) | ten years of daily bars: building, the readers, the fact log, a strategy driven bar by bar |
| [mutants.md](mutants.md) | mutation testing scores, crate by crate |
| [interpreter.md](interpreter.md) | Norsty Lisp programs over ten years of bars |
| [quantization.md](quantization.md) | quantization of the P&F shapes in Qdrant Edge: recall, latency, disk |
| [late-interaction.md](late-interaction.md) | MaxSim over a vector a column against our alignment and the shape vector |
| [search.md](search.md) | the research index in Qdrant Edge: nearest, honest in time, grouped, diverse |
