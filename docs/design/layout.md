# The Norsty repository layout

Update this file when a top-level folder or a crate appears or goes. The Terminal lives
here as `terminal/`; its crates are members of the root workspace (one lock) but not of its
default members, so GPUI is built only when a Terminal crate is named.

```
crates/              the core workspace (root Cargo.toml):
                     norsty_proto (the typed contract of answers, feed events and errors,
                     shared with the Terminal), norsty_api (the core's services as a library, one method
                     per answer; the CLI, `serve` and MCP call it), norsty_core (settings, keys, time, bars), norsty_data (the local store, the
                     synthetic demo market, quality), norsty_pnf (Point & Figure after du Plessis),
                     norsty_ingest (the download), norsty_search (Qdrant Edge: shapes, news),
                     norsty_emu (the emulated ledger), norsty_orders (the order path, limits,
                     the kill switch), norsty_alpaca (clients, stream, the account contract, the
                     mocked API and its conformance suite),
                     norsty_local (local models), norsty_charts (the chart core), norsty_sim
                     (seeded worlds), norsty_strategy (the Strategy trait and the driver),
                     norsty_backtest (the backtest, the event study, the trial ledger),
                     norsty_lfn (LLM functions: manifest, runner, cache, golden pins, the
                     Claude backends),
                     norsty_dsl (the strategy DSL: grammar, checker, interpreter, formatter),
                     norsty_programs (agents' programs: the store, the gates, the autonomous mode),
                     norsty_agents (the blind chart and the functions on P&F),
                     norsty_runtime (agents as processes: quotas, signals, supervisors, the clock),
                     norsty_cli (the `norsty` binary: serve, mcp, data, run, programs)
terminal/            Norsty on GPUI, root members out of the default: kit, motion, charts, data, mac, app,
                     xtask (icon, walk, shots, boundary)
strategies/          DSL programs (`*.nrs`), registered with their scenarios in src/
fuzz/                cargo-fuzz targets, its own workspace (the P&F builder, the DSL parser)
.claude/skills/      Claude Code skills for working with Norsty over `norsty mcp`
tickers/             the Terminal's ticker sets
testdata/            synthetic test vectors and fixtures
tools/               ci.sh, clippy.sh, demo.sh, githooks/ and helper scripts
docs/                design/ (this layout, the API, the decisions), pnf/ the notes on the book, bench/,
                     evals/, research/ notes
```

Local only, never in git: `data/` (the store), `_etc/` (the book and other references),
`_plan/` (the working plan), `tutor/`.
