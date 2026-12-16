<div align="center">

<img src="docs/img/logo.png" width="96" alt="Norsty logo">

# Norsty

**AI agents that research the market and write their trading strategies in their own Lisp.**<br>
**Written in Rust.**

[![Release](https://img.shields.io/github/v/release/northelks/norsty?include_prereleases&label=release&color=f59e0b)](https://github.com/northelks/norsty/releases)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![Rust](https://img.shields.io/badge/rust-stable%2C%202024%20edition-orange?logo=rust)](https://www.rust-lang.org)
[![Platform](https://img.shields.io/badge/macOS-Apple%20Silicon-black?logo=apple)](#install)
[![Status](https://img.shields.io/badge/status-MVP-yellow)](#status)

[Video](#see-it-in-action) · [Install](#install) · [Features](#features) · [Norsty Lisp](#norsty-lisp) · [How it works](#how-it-works) · [Crates](#the-crates) · [Build](#build-from-source) · [Author](#author)

<img src="docs/img/hero.jpg" alt="Norsty Terminal: NVDA in Point & Figure and candles, a program an agent wrote with the gates it passed, the agents' theses and the paper positions" width="100%">

<sub>Norsty Terminal on the bundled demo market (synthetic prices): NVDA in Point & Figure and candles, a
program a local Qwen3 8B wrote with the gates it passed, the agents beside the chart, paper positions below.</sub>

</div>

---

## What is Norsty

Norsty is a research platform for markets where the work is done by **LLM agents run as
processes**. A *researcher* reads blind charts and states a thesis, a *critic* drops the weak
ones, a *writer* turns a thesis into a program in **Norsty Lisp**, the project's own language,
and an *auditor* comes back later and writes what was learnt into memory. A program trades
only after it passes **every gate**, and only on paper.

- **No black-box AI trading.** Agents write strategies as short programs you can read, diff
  and replay; nothing trades until it survives the tests.
- **Time is honest.** Every fact carries the moment it became known, so nothing reads the
  future: not the charts, not the search, not the agents, not the gates.
- **One core, two surfaces.** A desktop app on [GPUI](https://www.gpui.rs) and the `norsty`
  CLI with an MCP server for Claude, both on one core (`norsty serve`); 21 crates and ~90k
  lines of Rust.

The market is read through **Point & Figure**, built chapter by chapter after Jeremy du
Plessis, *The Definitive Guide to Point and Figure*, and as a sequence of tokens (`X4 O3 X5`)
the language matches patterns on. Candles are there to look at, not to compute on.

## See it in action

<a href="https://norsty.org/features/#video">
  <img src="docs/img/video.jpg" alt="Play the video: a five-minute walkthrough of Norsty Terminal" width="100%">
</a>

A five-minute walkthrough of the Terminal on the demo market: NVDA in Point & Figure and
candles, `catapult-breakout` as a local Qwen3 8B wrote it, the gates it passed, and the paper
positions with their stops. [Watch it on norsty.org](https://norsty.org/features/#video).

## Install

Norsty is a macOS app for Apple Silicon. It opens on a **bundled demo market**: fifty large US
companies under their real names with **synthetic prices** from a seeded model, today's
session played live, company profiles and filings from SEC EDGAR, and a recorded run of the
agents. No account, key or network needed.

```sh
curl -fsSL https://raw.githubusercontent.com/northelks/norsty/main/tools/install.sh | sh
```

The script is short on purpose ([read it](tools/install.sh)): it fetches the newest
[release](https://github.com/northelks/norsty/releases), checks its SHA-256 sum, puts
`Norsty.app` into `/Applications` and links the `norsty` CLI into `~/.local/bin`. Or download
the `.dmg` from the [releases page](https://github.com/northelks/norsty/releases). The app is
signed ad hoc and not notarised yet.

For real market data, connect your own free [Alpaca](https://alpaca.markets) paper account
from the **MVP** chip in the title bar. Keys stay in the macOS Keychain.

## Features

### 🧠 Agents run like processes

Each agent is a process with a pid, a quota of tokens and money, and signals you can send it.
Erlang-style supervisors restart one that crashes, and every run goes into a journal you can
replay to the bit. The Agents screen is `htop` for them, in five tabs: who is running, what each
one last said, which programs are climbing the gates, the theses with their lessons, and the
studies (the shape map, breadth, a flame graph of the agents' calls, the deflated Sharpe
against the number of tries).

<img src="docs/img/agents.jpg" alt="The Agents overview: eight agents with their calls, programs through the gates, the gate funnel, the live log" width="100%">

### 📜 Strategies you can actually read

The writer turns a thesis into a dozen lines of Norsty Lisp. You see the thesis, the code, every
gate it passed with its numbers, and the exact days its rules fired on the chart. No weights,
no black box: if you do not like a rule, you can see it.

<img src="docs/img/program.jpg" alt="A program as an agent wrote it, with its thesis, the gates it passed and where its rules fired" width="80%">

### 🔍 Search that cannot peek at the future

"Show me charts that looked like this one." Past Point & Figure stretches are found by shape
and by their tokens at once (Qdrant Edge, inside the app), and each comes with what happened
next. Every search is cut at the moment the fact became known, so the past never borrows from
the future.

<img src="docs/img/search.jpg" alt="Hybrid search: twelve past P&F stretches like MSFT's newest, with what came after each" width="100%">

### ⏱️ Ten years, bar by bar

Step a strategy through history one bar at a time and watch each decision appear: entries,
stops, the equity curve against buy and hold. Costs are Alpaca's, splits are applied only once
they were announced, and every variant an agent tries is counted, so the best of a hundred
tries is not mistaken for skill.

<img src="docs/img/simulation.jpg" alt="The simulation: a strategy stepped bar by bar over ten years, with its trades, equity and drawdown" width="100%">

### 🕰️ A time machine for every fact

Every signal, count, fulcrum and trend line goes into an append-only log with the bar at which
it became known. Drag the slider back to any day and the chart holds only the bars up to it,
with the facts that were known then and the ones new at that bar lit. Programs, search and the
agents read the same log, so none of them can use a fact before its bar.

<img src="docs/img/time.jpg" alt="The time machine: NVDA's chart built up to a picked bar, with the facts known by then, newest first" width="100%">

### ✅ Theses that get graded

The researcher says *up* or *down* and why. Weeks later the auditor checks what the chart
really did, marks it right or wrong, and writes a short lesson into memory for next time. The
running score is on screen, including the misses.

<img src="docs/img/theses.jpg" alt="Theses with their outcomes and the auditor's lessons" width="100%">

### 📈 A terminal made for Point & Figure

Live P&F with candles beside it, every construction method from the book, 45° trend lines
with their touches, fulcrums, signals, price targets clustered on the price axis and stops;
informing charts of the same symbol and relative strength against SPY; watchlists, company profiles with SEC filings, and the paper
positions with their stops. The kill switch is always in the corner.

<img src="docs/img/company.jpg" alt="The Company window over the Research screen: profile, a year of closes and SEC filings" width="100%">

### And under the hood

- **The book as code.** `norsty_pnf`, the whole book mapped section by section: 1-, 2-, 3- and
  5-box reversal; close, high/low and OHLC; log scale; volatility boxes; patterns, fulcrums,
  catapults, 45° trend lines and their strength, counts, stops, several charts of one
  instrument, relative strength, P&F of indicators, breadth, chapter 8's optimisation and the
  scan. Property tests and a fuzz target check that the fact log of the first `n` bars is the
  whole log cut at `n`; a chart turned upside down must give the mirrored facts (that test
  found four one-sided rules). Mutation testing and snapshot tests keep the tests honest.
- **Price as a sequence.** A chart as tokens, decodable back into the same columns.
  `norsty grep 'X.= O.. X.>'` searches the universe and dates each match by the bar it became
  known; Smith-Waterman alignment compares two charts.
- **LLM calls as typed functions.** `norsty_lfn`: typed input and output, a JSON Schema the
  model must fill, a budget, golden cases, and a cache that makes runs on history
  deterministic. Claude or local models (Qwen3 through mistral.rs on Metal, with decoding
  constrained by the schema) behind one trait.
- **One API, two surfaces.** `norsty serve` answers the Terminal over JSON-RPC with typed
  methods (`norsty_proto`) and a live feed; the CLI subcommands answer the same in JSON.
- **Claude Code at the wheel.** `norsty mcp` serves the same methods as MCP tools, in tiers
  (`--tier read|control`): charts, programs, gates, the runtime and every LLM function. Claude
  reads a chart, spawns an agent, asks why a gate failed. No tool places an order, and the
  kill switch and the keys are never tools.
- **Retrieval in the agents' loop.** The news reader gets headlines as of the breakout's bar;
  the writer gets the lessons it may see and charts of other symbols that looked the same,
  with what came after them. Programs are compared by their rules, so a renamed copy counts
  as the same try.
- **One order path.** Hard limits (risk per trade, positions, the day's loss, the kill switch)
  live in Rust, out of any program's and any agent's reach; idempotent client ids,
  reconciliation, stops at the broker. Tested against a mocked Alpaca API only.

## Norsty Lisp

A strategy, exactly as an agent wrote it:

```lisp
; Long on a basic buy above the main 45° support line, flat on the first basic sell or at
; the stop a box under the last O column.
(strategy "pnf-trend"
  (version 1)
  (chart (box-pct 1.0) (reversal 3) (method close))
  (entry long
    (on-signal buy (pattern double triple multiple))
    (when (above-trend-line)))
  (exit
    (on-signal sell (pattern double triple multiple)))
  (stop
    (initial (- (low (col O -1)) (boxes 1))))
  (risk (max-risk-pct 0.5) (max-positions 3)))
```

S-expressions over the chart's facts: signals, columns, 45° lines and column patterns written
like tokens; v1 adds exits on targets and after N columns, held levels, relative strength
against a benchmark (`(relative "SPY")`, `(rs-buy)`) and informing charts (`(inform ...)`). **No loops, no variables, no model calls inside**, so a program can be checked,
formatted, diffed, replayed and judged. A `risk` form is required, and it may only tighten the
hard limits. The one-page grammar doubles as the writer's prompt and as constrained decoding
on a local model, and the checker tells the agent what to fix:

```text
error 11:23 max-risk-pct 5 is out of range; expected above 0 and at most 1
hint: a program may only tighten the hard limits
```

Claude gets the same checker as the `dsl_validate` tool, with lints for parts that contradict
each other or never fire; `norsty dsl check|fmt|show|grammar FILE.nrs` runs it from a shell.
Similar programs come with `explain`, what each does in plain words.

## How it works

```text
  Alpaca (your keys) ─► norsty ingest ─► local store: Parquet bars and news, SQLite
                                               │
     norsty_pnf (the book) ─► the fact log ────┼─► tokens: X7> O3< X5=, grep, alignment
                                               ├─► Qdrant Edge: shapes (dense + BM25), events,
                                               │   programs, news (hybrid)
     lfn (typed LLM calls) ─► runtime (processes, quotas, one clock, a journal) ─► agents
     agents write Norsty Lisp (*.nrs)  ─► gates: checker → scenarios → simulation →
                                          held-out → emulator → shadow ─► autonomous paper
     norsty_api ─► norsty serve (JSON-RPC) ─► Norsty (GPUI): Research · Agents
               └─► norsty mcp (the same methods, in tiers) ─► Claude Code
```

A program reaches the paper account only after every gate says yes:

| # | Gate | What it checks |
|---|------|----------------|
| 1 | **Checker** | Grammar, types, ranges, the risk form. Errors with a place, what was expected and a hint. |
| 2 | **Scenarios** | Token strings like `O6 X4 O3 X5` built into bars: unit tests for a chart. |
| 3 | **Simulation** | Years of history with Alpaca's costs: enough trades, a deflated Sharpe over every try, a drawdown no worse than the index. |
| 4 | **Held-out** | The most recent stretch, kept from the writer; it learns only *passed* or *failed*, a few times per family. |
| 5 | **Emulator** | An event-sourced ledger with Alpaca's order rules; decisions must match the backtest. |
| 6 | **Shadow** | A month of trading days of decisions on closing bars, recorded, no orders. |
| → | **Paper** | Alpaca paper, only in the autonomous mode you switch on, under the hard limits in Rust. |

## Results, stated plainly

- Similar P&F shapes do **not** predict the next twenty bars: the information coefficient on
  held-out stretches is indistinguishable from zero. Search is judged on finding the same
  shape, not on returns.
- A blind LLM chart reader does **not** beat "always up" yet.
- The book's advice to optimise box and reversal per stock (chapter 8), over the 100 largest
  symbols with all **8,740 tries counted**: no symbol's best parameters beat the best of as
  many tries by luck.
- `pnf-trend` passed the gates on real history (2016–2023, then the held-out check):
  **+4.6% in eight years** with a far smaller drawdown than SPY. Small, and stated as such.

## The crates

One Cargo workspace with one lock: the core in `crates/`, the app in `terminal/`, out of the
default members, so a plain `cargo build` or `cargo test` stays on the core. The map is in [docs/design/layout.md](docs/design/layout.md).

| Crate | What it is |
|-------|-----------|
| `norsty_pnf` | Point & Figure after du Plessis, chapter by chapter |
| `norsty_dsl` | Norsty Lisp: reader with spans, checker with lints, formatter, `explain`, a program's identity, interpreter on the fact log |
| `norsty_lfn` | LLM functions: typed I/O, manifests, schema-checked answers, a deterministic cache |
| `norsty_local` | Local models: mistral.rs on Metal, decoding constrained by JSON Schema |
| `norsty_runtime` | Agents as processes on tokio: syscalls, scheduling, quotas, signals, OTP-style supervisors |
| `norsty_agents` | The agents' LLM functions on P&F with their golden cases |
| `norsty_programs` | The store of agents' programs (versions, authors, theses, lineage) and the gates |
| `norsty_search` | BM25 and vectors on Qdrant Edge, hybrid ranking for news, companies and the journal |
| `norsty_sim` | Deterministic simulation: seeded worlds, faults, a virtual clock, scenarios, properties |
| `norsty_backtest` | Event-driven backtests with Alpaca's fees, splits as known at each bar, the event study |
| `norsty_emu` | The emulator ledger as an event log in SQLite; the book is a fold |
| `norsty_orders` | The order path: hard limits, the halt, idempotent client ids, reconciliation |
| `norsty_alpaca` | Alpaca: market data and trading clients, the stream, the mocked API and its conformance suite |
| `norsty_ingest` | Resumable, paced downloads of bars and news from your own Alpaca login, FRED series |
| `norsty_data` | The local store: Parquet in pure Rust, Arrow IPC caches, data versions |
| `norsty_strategy` | Strategies and agents in plain Rust, with agent answers recorded for exact replay |
| `norsty_charts` | One chart core, many renderers: a serde spec laid out into draw ops, SVG output, WASM |
| `norsty_proto` | The wire types of the API: every answer and feed event, with generated schemas |
| `norsty_api` | One core behind `serve`, MCP and the CLI: typed methods over the store, programs, search and the runtime |
| `norsty_core` | Settings, secrets, tracing, bars, time and money types |
| `norsty_cli` | The `norsty` binary: data, `serve`, P&F, programs, the optimisation, agents, the MCP server |

## Build from source

Needs Rust (stable). The app is macOS only; the core crates build anywhere.

```sh
git clone https://github.com/northelks/norsty && cd norsty
cargo build --release -p norsty_cli                    # the `norsty` binary
target/release/norsty data demo /tmp/norsty-demo       # a synthetic market, no keys needed
cargo run --release -p norsty-terminal                 # the app (opens on the demo)
```

With your own Alpaca keys in `.env` (see [.env.example](.env.example)):

```sh
target/release/norsty ingest run                       # download bars and news
target/release/norsty tokens AAPL                      # the chart as tokens
target/release/norsty grep 'X.= O.. X.>' --last 1      # a pattern over the universe
target/release/norsty programs list                    # the agents' programs and their gates
target/release/norsty dsl check strategies/pnf_trend.nrs  # the checker on a program
target/release/norsty mcp --tier read                  # the MCP server for Claude
```

`tools/ci.sh` runs what CI runs: fmt, clippy with warnings denied, the tests, cargo-deny and
the unused-dependency check. [AGENTS.md](AGENTS.md) has the rules of the code for people and
their coding agents.

## Status

Norsty is an **MVP** (`0.1.0-mvp.N`): pre-1.0 software from one author, not notarised, with no
security review. It trades on **paper accounts only**, never with money, and only in the
autonomous mode you switch on. Alpaca is the only broker; US stocks only.

**Your data.** Norsty ships no market data and redistributes none: you download it with your
own Alpaca login. The demo's prices are synthetic; its company data is public SEC EDGAR data.
The notes on the book in [docs/pnf/](docs/pnf/) are in our own words; the book itself is not
in the repository.

## Author

Ihar Petushkou ([@northelks](https://github.com/northelks))

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option. The attribution is in [NOTICE](NOTICE).

Unless you explicitly state otherwise, any contribution intentionally submitted for
inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as
above, without any additional terms or conditions.

## Disclaimer

```text
NORSTY IS RESEARCH AND ENGINEERING SOFTWARE. IT IS NOT A FINANCIAL SERVICE,
A BROKER, AN INVESTMENT ADVISER OR A SOURCE OF TRADING SIGNALS.

1. No advice. Nothing in this repository, the application, the command-line
   interface, their output or the project's channels constitutes financial,
   investment, legal or tax advice, or a recommendation, solicitation or offer
   to buy or sell any security or other financial instrument.

2. Paper trading only. The application places orders only on Alpaca paper
   accounts with simulated funds, and only in an autonomous mode enabled by the
   user. It is not designed, tested or intended for use with real money.

3. Data and results. The demonstration market and all screenshots use
   synthetic prices. Backtests, simulations and studies describe past or
   simulated conditions only. Past performance, simulated or actual, does not
   indicate or guarantee future results.

4. Language models. Output of language models, local or hosted, may be
   inaccurate, inconsistent or manipulated. Theses and programs produced by
   agents are experimental and are not judgements of any kind.

5. No warranty; limitation of liability. THE SOFTWARE IS PROVIDED "AS IS",
   WITHOUT WARRANTY OF ANY KIND, UNDER THE MIT LICENSE OR THE APACHE LICENSE,
   VERSION 2.0, AT THE USER'S OPTION. THE
   USER IS SOLELY RESPONSIBLE FOR ITS USE AND FOR ANY DECISION MADE WITH IT.
   TO THE EXTENT PERMITTED BY LAW, THE AUTHOR SHALL NOT BE LIABLE FOR ANY LOSS
   OR DAMAGE ARISING FROM THE SOFTWARE OR ITS USE.

6. Third parties. Alpaca, Anthropic and SEC EDGAR are independent services
   governed by their own terms. Company names in the demonstration market
   label synthetic series only; no affiliation or endorsement is implied.
```

---

<p align="center">
  <img src="docs/img/logo.png" width="32" alt="Norsty"><br>
  <sub>Built in Rust 🦀 · Point &amp; Figure · Agents that show their work</sub>
</p>
