# The Norsty repository layout

Update this file when a top-level folder or a crate appears or goes. The Terminal lives
here as `terminal/`; its crates and `norsty_ui` are members of the root workspace (one lock)
but not of its default members, so GPUI is built only when one of them is named.

```
crates/              the core, and the graphics:
  norsty_market      time, bars, the clock, tickers, signals, the held-out date
  norsty_data        the local store (Parquet, SQLite), the synthetic demo market, quality;
                     `ingest`: the daily bars of the market, 5-minute bars of a list
  norsty_backtest    the `Strategy` trait, strategies and their settings, the engine, Alpaca's
                     fees, the trial ledger; `asked`: what a strategy may ask a function agent;
                     knows no broker, no store and no model
  norsty_alpaca      all talk with Alpaca: the download client, trading, the stream;
                     `orders`: the order path, hard limits, the kill switch
  norsty_agents      the function agents; `lfn`: typed LLM calls; `runtime`: agents
                     as processes
  norsty_proto       the wire types, shared with the Terminal
  norsty_cli         the `norsty` binary. `api`: one method per answer, knows nothing of the
                     others, `api/own.rs`: the user's own strategies and their build; `commands`: what a person types; `serve`: JSON-RPC, MCP and the
                     live feed; `agents`: `norsty run`; `demo`: the demo's feed and broker
  norsty_ui          the graphics on GPUI: the look, components, motion and charts; of the
                     core it knows only `norsty_market`
terminal/            the desktop app, built from `norsty_ui`: app, mac, xtask (icon, walk, shots,
                     boundary)
.claude/skills/      Claude Code skills for working with Norsty over `norsty mcp`
tickers/             the Terminal's ticker sets
tools/               ci.sh, clippy.sh, demo.sh and helper scripts
docs/                design/ (this layout, the API, the decisions), research/ notes
```

Local only, never in git: `data/` (the store).
