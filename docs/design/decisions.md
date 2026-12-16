# Architecture decisions

The decisions that shape Norsty, each with its date and why. A newer entry wins where two
differ. The repository layout is in [layout.md](layout.md), the interface in [api.md](api.md).

## The product

| Date | Decision | Why |
|---|---|---|
| 2026-12-09 | Norsty is a platform where AI agents research markets and write their strategies in the project's own language; Point & Figure is its analytics, not its name. | The agents and the language are the work; P&F is what they reason about. |
| 2026-12-07 | Point & Figure is the only analytics, after Jeremy du Plessis' *The Definitive Guide to Point and Figure*, chapter by chapter; candles are for viewing only. | One method, done fully and objectively, can be checked against its book; mixed indicators cannot. |
| 2026-12-07 | US stocks through Alpaca; broad and sector ETFs only as benchmarks and breadth; no options, crypto or forex. Worlds go history → emulated (Alpaca's costs and rules) → Alpaca paper. | One broker, one asset class, and each world a strict step closer to real money. |
| 2026-12-10 | No market data in the repository; users download with their own Alpaca keys; tests and the demo use synthetic series. | Redistribution of market data is not allowed. |

## The language and the agents

| Date | Decision | Why |
|---|---|---|
| 2026-12-09 | Norsty Lisp (`.nrs`): S-expressions on P&F facts and token patterns, read → checked (types, ranges, risk, errors an agent can fix) → interpreted with no model call inside. A built-in comes only with a thesis that needs it, a golden case and a property test. | Agents need a small language whose every program can be checked before it runs and replayed exactly. |
| 2026-12-08 | Agents are LLM functions (typed, narrow, one job each) run by a runtime that manages them as an OS manages processes: quotas, signals, supervisors, memory, one clock, a journal for replay; on Claude and on local models. | Narrow typed calls can be cached, tested with golden cases and replayed; processes can be stopped. |
| 2026-12-08 | Agents write programs; gates decide what may trade: checker → scenarios → simulation → held-out check → emulator → shadow. | A model's output earns trust only through checks it cannot influence. |
| 2026-12-08 | Hard limits (risk a trade, positions, the day's loss, the kill switch) live in Rust, out of any program and out of the agents' reach. The autonomous paper mode is the user's switch. | The safety of the account must not depend on what a model writes. |

## Honest research and time

| Date | Decision | Why |
|---|---|---|
| 2026-12-07 | Every P&F fact carries the bar at which it became known; every read filters on `known_at`, never on the event's own time. | A backtest that sees a bar early is a lie that looks like a strategy. |
| 2026-12-16 | P&F facts live in one append-only log, built whole for known history or bar by bar for live bars; property tests hold the two equal and every prefix honest. Readers take the log instead of recomputing. | One source of truth that cannot drift, and a run over ten years in under a millisecond. The tests that hold it found two facts that read later bars. |
| 2026-12-07 | A strategy-writing agent never sees the held-out period; every variant it tries is a trial of one family in a ledger, and the deflated Sharpe counts them all. | Search over variants finds luck; counting every try is the only correction. |
| 2026-12-08 | Charts go to models blind (no symbol, dates or prices); agents never read raw news, only labelled headlines known by then. | A model that recognises the stock or the date can recall what happened next. |

## The interface

| Date | Decision | Why |
|---|---|---|
| 2026-12-15 | One interface for the Terminal and Claude: `norsty serve`, JSON-RPC 2.0 over stdio, methods from one table with argument schemas generated from typed messages (`norsty_proto`). | One-shot processes, a separate feed and a hand-written MCP server described the same data three ways. |
| 2026-12-15 | The transport is stdio: `serve` is a child of the Terminal, one per store. | No port to secure; the child ends with its parent. |
| 2026-12-15 | MCP is `serve`'s table with MCP framing, our own JSON-RPC, no MCP library; tools come in rights tiers (read, control, never); no order and no kill switch through MCP, held by a test. | The protocol is small; the tiers keep a model away from the user's controls. |
| 2026-12-15 | Crates are not merged into fewer. | Narrow crates keep the boundaries (the Terminal knows no broker) checkable. |

## Storage and dependencies

| Date | Decision | Why |
|---|---|---|
| 2026-12-07 | SQLite is the truth (programs, theses, journals), Parquet holds prices, Qdrant Edge is an index rebuilt from them. | Each store does what it is good at; the index can always be thrown away. |
| 2026-12-07 | All Rust: crates from crates.io when they beat our own; no Python and no C++. | One toolchain, one set of lints, one binary. |
| 2026-12-15 | Licensed MIT OR Apache-2.0. | The Rust ecosystem's usual choice. |
