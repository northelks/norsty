# Architecture decisions

The decisions that shape Norsty, each with its date and why. A newer entry wins where two
differ. The repository layout is in [layout.md](layout.md), the interface in [api.md](api.md).

## The product

| Date | Decision | Why |
|---|---|---|
| 2026-12-24 | Norsty is a terminal for quantitative development: a strategy is thought of, tested on history, debugged decision by decision and run on Alpaca paper. Point & Figure and its token sequences are removed. | P&F shapes did not predict returns here, and one method filled most of the code; the work is testing ideas honestly, whatever they rest on. |
| 2026-12-07 | US stocks through Alpaca; broad and sector ETFs only as benchmarks and breadth; no options, crypto or forex. Stages go history with Alpaca's fees → Alpaca paper. | One broker, one asset class, and each world a strict step closer to real money. |
| 2026-12-10 | No market data in the repository; users download with their own Alpaca keys; tests and the demo use synthetic series. | Redistribution of market data is not allowed. |

## Strategies and agents

| Date | Decision | Why |
|---|---|---|
| 2026-12-24 | Strategies are Rust behind one trait: they name what to hold and why, the engine makes the orders. Norsty Lisp, the store of programs and its gates are removed. | The compiler, the tests and a reviewed diff check more than a language of our own did, and there is one engine for the test and for paper. |
| 2026-12-24 | A strategy decides on bars of 5 minutes to a day; the bars of a finer timeframe lie over the market's days, and the figures are counted from the account at each day's end. A test is refused when stocks of the group lack their bars. | One engine and comparable figures for every timeframe; stocks left out silently would be the ones that later failed. |
| 2026-12-24 | Before paper a strategy needs two things: it decides the same when later days are cut off, and its run on history is in the ledger. A weak result is shown, not blocked. | Paper is where ideas are tried quickly; what must never pass is a strategy that reads the future. |
| 2026-12-24 | Agents propose, criticise and explain; code counts every number they see. | A model's arithmetic cannot be trusted, and its judgement can be checked against the figures. |
| 2026-12-08 | Agents are LLM functions (typed, narrow, one job each) run by a runtime that manages them as an OS manages processes: quotas, signals, supervisors, memory, one clock, a journal for replay; on Claude. | Narrow typed calls can be cached, tested with golden cases and replayed; processes can be stopped. |
| 2026-12-08 | Hard limits (risk a trade, positions, the day's loss, the kill switch) live in Rust, out of the strategies' and the agents' reach. Paper trading is the user's switch. | The safety of the account must not depend on what a model writes. |

## Honest research and time

| Date | Decision | Why |
|---|---|---|
| 2026-12-07 | Every read filters on when a fact became known, never on the event's own time. | A backtest that sees a bar early is a lie that looks like a strategy. |
| 2026-12-07 | No agent sees the held-out period (2024 on); every variant tried is a trial of one family in a ledger, and the deflated Sharpe counts them all. | Search over variants finds luck; counting every try is the only correction. |
| 2026-12-08 | Prices go to models blind (moves in percent, no symbol, dates or prices); agents never read raw news, only labelled headlines known by then. | A model that recognises the stock or the date can recall what happened next. |

## The interface

| Date | Decision | Why |
|---|---|---|
| 2026-12-15 | One interface for the Terminal and Claude: `norsty serve`, JSON-RPC 2.0 over stdio, methods from one table with argument schemas generated from typed messages (`norsty_proto`). | One-shot processes, a separate feed and a hand-written MCP server described the same data three ways. |
| 2026-12-15 | The transport is stdio: `serve` is a child of the Terminal, one per store. | No port to secure; the child ends with its parent. |
| 2026-12-15 | MCP is `serve`'s table with MCP framing, our own JSON-RPC, no MCP library; tools come in rights tiers (read, control, never); no order and no kill switch through MCP, held by a test. | The protocol is small; the tiers keep a model away from the user's controls. |
| 2026-12-24 | Fewer crates: the order path is a module of `norsty_alpaca`, the download of `norsty_data`, the LLM functions and the runtime of `norsty_agents`. | A crate earns its place by a boundary something checks or a client that needs it alone; these had neither. |

| 2026-12-25 | A strategy asks a model only through a typed function agent, and a test runs on kept answers. | Asking first and running after makes a test repeat exactly and cost nothing the second time. |
| 2026-12-25 | A question to a function agent holds no date, no symbol and no price, only figures counted by code. | A model has read the news of the tested years and could answer from memory; blind figures give it less to recall, though not a proof. |
| 2026-12-25 | The Terminal shows a strategy as its code, with short captions at the steps and fields in the place of its numbers; one button leaves only the code. | The code is what runs. Cards around it took the room it needs; a bare editor said nothing of what a line is for. |
| 2026-12-25 | Every strategy runs on 5, 15 and 30 minutes and an hour too, and its settings still count trading days. | 231 bars of 5 minutes would be another idea under the same name; finer bars change when it decides and deals. |
| 2026-12-26 | The user's own strategies live in a cargo package of theirs, `~/.norsty/strategies`; `norsty strategy build` makes a `norsty` of them and the released core, and the shipped `norsty` hands over to it. The built-in ones are not edited in place, only copied. | One needs no checkout of Norsty and an update cannot collide with one's work. Rust has no stable binary interface for plugins, and WASM would need the same compiler and wrap every call. |
| 2026-12-25 | Strategies with function agents stay off paper. | What happens when the model does not answer in time is not decided yet. |

## Storage and dependencies

| Date | Decision | Why |
|---|---|---|
| 2026-12-07 | SQLite is the truth (theses, journals), Parquet holds prices. | Each store does what it is good at; the index can always be thrown away. |
| 2026-12-07 | All Rust: crates from crates.io when they beat our own; no Python and no C++. | One toolchain, one set of lints, one binary. |
| 2026-12-15 | Licensed MIT OR Apache-2.0. | The Rust ecosystem's usual choice. |
| 2026-12-24 | Local models are removed: agents run on Claude only. | A heavy dependency for models that did not beat the baselines; one backend is simpler. |
| 2026-12-24 | Qdrant and semantic search are removed: news is read by symbol and time from SQLite, memory is recalled by shared words. | Like shapes did not predict returns, and the stores are small; an index of its own cost a hundred crates. |
