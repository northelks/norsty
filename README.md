<div align="center">

<img src="docs/img/logo.png" width="96" alt="Norsty logo">

# Norsty

**A desktop terminal for quantitative development.**<br>
**Think of a strategy, test it on history, debug every decision, run it on paper. Rust and GPUI.**

[![Release](https://img.shields.io/github/v/release/northelks/norsty?include_prereleases&label=release&color=f59e0b)](https://github.com/northelks/norsty/releases)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![Rust](https://img.shields.io/badge/rust-stable%2C%202024%20edition-orange?logo=rust)](https://www.rust-lang.org)
[![Platform](https://img.shields.io/badge/macOS-Apple%20Silicon-black?logo=apple)](#install)
[![Status](https://img.shields.io/badge/status-MVP-yellow)](#status)

[Install](#install) · [Features](#features) · [A strategy](#a-strategy) · [How it works](#how-it-works) · [Crates](#the-crates) · [Build](#build-from-source) · [Author](#author)

<img src="docs/img/market.jpg" alt="Norsty Terminal, the Market section: one stock in candles, the watchlist, the positions, and the stock's panel" width="100%">

<sub>The bundled demo market (synthetic prices): a stock in candles, the strategy on paper and its positions.</sub>

</div>

---

## What is Norsty

Norsty is where a trading idea is turned into code and then questioned. A strategy is a short
piece of Rust that says which stocks to hold and why. Norsty runs it over years of bars, daily
or down to five minutes,
shows every decision with its reason, counts every variant you tried, and, when you say so,
trades it on an Alpaca **paper** account through the same engine.

- **Time is honest.** A strategy sees the market through a view that ends at the day it
  decides on. The group of stocks is the one of that day, and a split counts from its day.
- **Luck is counted.** Every variant tried goes into a ledger, and the deflated Sharpe ratio
  is judged against all of them. The history from 2024 on is held out from the app and from
  the agents.
- **Models judge, code counts.** Language models criticise, explain and answer narrow typed
  questions, some of them for a strategy; every number they see is computed in Rust. They
  place no orders. Claude changes a strategy's code only when you ask it to, in the talk under it.

## Install

Norsty is a macOS app for Apple Silicon. It opens on a **bundled demo market**: fifty large US
companies under their real names with **synthetic prices** from a seeded model, with today's
session played live. No account, key or network needed.

```sh
curl -fsSL https://raw.githubusercontent.com/northelks/norsty/main/tools/install.sh | sh
```

The script is short on purpose ([read it](tools/install.sh)): it fetches the newest
[release](https://github.com/northelks/norsty/releases), checks its SHA-256 sum, puts
`Norsty.app` into `/Applications` and links the `norsty` CLI into `~/.local/bin`. The app is
signed ad hoc and not notarised yet.

For real market data, connect your own free [Alpaca](https://alpaca.markets) paper account
from the **MVP** chip in the title bar. Keys stay in
`~/.norsty/keys.env`, readable by you only.

## Features

### The code first

A strategy is shown as its Rust, with a short caption where a new step begins; one button hides
them and leaves the file as it is. The numbers are fields among the code: type a value or take it
from the list, and the next run uses it, or write it into the source. Under the code is a talk with
Claude about this strategy: it edits the files, shows the diff, and you build or undo.

<img src="docs/img/code.jpg" alt="The Strategies section: five strategies, the Rust of one of them with fields for its numbers, and its test on the right" width="100%">

### A debugger for strategies

The test stands to the right of the code. Run a strategy over a group of stocks and step through its decisions: what it looked at, the
number each stock was judged by, why it was taken or left, and what was then bought and sold.
Keep a run and set the next variant beside it: the figures, the curves, the stocks in common.

<img src="docs/img/strategies.jpg" alt="The strategy debugger: two runs side by side, the figures against the group, one decision with its reasons and its fills" width="100%">

### Paper trading, expected against got

Put one strategy on paper and see each order's price in the plan beside the price it was
filled at, and what the difference cost. Hard limits, a stop under every purchase and the kill
switch are in Rust, out of the strategy's reach.

<img src="docs/img/paper.jpg" alt="Paper trading: every order of the newest decision with the expected price, the fill and the difference" width="100%">

### Function agents

A model call with the signature of a Rust function. `steady_momentum` ranks stocks in code and asks
`read_market(Breadth) -> Posture` how much of the capital to hold; `judged_dips` asks
`pick_dips(Dips) -> Picks` which falls to buy. The questions carry no date, name or price. A test
first collects what is missing, has it answered once (`--ask`), and then runs on the kept answers, so
it repeats exactly. Such strategies run on history only for now.

<img src="docs/img/function-test.jpg" alt="A test of steady_momentum with the function agent's answer over the stocks of a decision" width="100%">

### Agents as processes

`norsty run study` tests a strategy, writes the finding, attacks it with a separate critic, and
explains the result in plain words. `norsty run watch` follows a stock and reads the news when
it moves more than it usually does. Agents run on Claude as processes with a pid, quotas of tokens and money, signals
and supervisors, and a journal a run can be replayed from.

### The market

Candles in one to six charts, live prices, a panel with the stock's returns, ranges and your
position in it, news from Alpaca, company profiles with SEC
filings, watchlists, and the paper account's positions and orders with their stops.

### One interface for the app and for Claude

`norsty serve` answers the Terminal over JSON-RPC with typed methods. `norsty mcp` serves the
same methods to Claude Code as MCP tools, in tiers. No tool places an order, and the kill
switch and the keys are never tools.

## A strategy

One trait, one question at the close of every bar: what should the account hold now, and why?

```rust
pub trait Strategy {
    fn name(&self) -> &str;
    /// Its settings as text: what the ledger tells variants apart by.
    fn settings(&self) -> String;
    /// The bars it decides on, 5 minutes to a day.
    fn timeframe(&self) -> Tf { Tf::D1 }
    /// The portfolio wanted after the bar's close; `None` leaves the account alone.
    fn decide(&mut self, now: &View<'_>) -> Option<Vec<Choice>>;
}
```

`View` ends at the close of the bar, so there is no later price to read by mistake. A `Choice` is a
stock, the number it was judged by, the share of the capital it should hold and the reason in
words. The engine deals at the next bar's open with Alpaca's fees and slippage. The whole of
[momentum](crates/norsty_backtest/src/strategies/momentum.rs) is about ninety lines.

Your own strategies live apart from Norsty, in `~/.norsty/strategies`, a small cargo package. You need Rust and
not this repository:

```sh
norsty strategy new my_momentum --from momentum   # a copy to change; without --from, a small one that runs
norsty strategy build                             # norsty and the app then have it
norsty strategy test my_momentum
```

Strategies run on 5, 15 and 30 minutes and an hour besides the day. Their settings still count
trading days; finer bars change when they decide and deal. The figures are always counted from the
account at the end of each day, so runs on different bars compare. Paper trading follows daily strategies so far.

## How it works

```text
  Alpaca (your keys) ─► norsty ingest ─► local store: Parquet bars, SQLite news
                                               │
                        a Strategy in Rust ─► backtest ─► decisions, fills, the trial ledger
                                               │
     you switch it on ─► norsty run trade ─► the order path (limits, stops, halt) ─► Alpaca paper
                                               │
     norsty_cli ─► norsty serve (JSON-RPC) ─► the Terminal (GPUI)
               └─► norsty mcp ─► Claude Code
```

A strategy goes on paper only when it decides the same with the later days cut off (it does
not read the future) and its run on history is finished. A weak result is shown next to it,
not blocked: paper is for trying things out.

## Results, stated plainly

Momentum over the 100 most traded stocks, 2018 to 2023, with fees and slippage: **+12.0% a
year, Sharpe 0.49, deepest fall −58%**. The same stocks in equal parts: +9.5% a year, Sharpe
0.56, deepest fall −32%. More money for more risk, so no evidence of an edge. The group is
chosen anew each month and holds the stocks that later left the exchange too.

## The crates

| Crate | What it is |
|-------|-----------|
| `norsty_backtest` | The `Strategy` trait, the strategies, the engine, Alpaca's fees, the trial ledger |
| `norsty_data` | The local store in Parquet and SQLite, the demo market, the downloads |
| `norsty_alpaca` | Market data, the stream, the order path with its hard limits |
| `norsty_agents` | Typed LLM functions with golden cases, and the runtime that runs them as processes |
| `norsty_proto` | The wire types |
| `norsty_market` | New York time, bars, the clock, tickers, signals |
| `norsty_cli` | The `norsty` binary: one typed method per answer, behind its commands, `serve` and MCP |
| `norsty_ui` | Our GPUI graphics: the look, controls, lists, windows, candles; of the core it knows only `norsty_market` |

One Cargo workspace. The app is in `terminal/` and is built from `norsty_ui`; both are out of
the default members, so a plain `cargo build` stays on the core. The map: [docs/design/layout.md](docs/design/layout.md).

## Build from source

Needs Rust (stable). The app is macOS only.

```sh
git clone https://github.com/northelks/norsty && cd norsty
cargo build --release -p norsty_cli                    # the `norsty` binary
target/release/norsty data demo /tmp/norsty-demo       # a synthetic market, no keys needed
cargo run --release -p norsty-terminal                 # the app
```

With your own Alpaca keys in `.env` (see [.env.example](.env.example)):

```sh
target/release/norsty ingest daily                     # the market's daily bars, splits, dividends
target/release/norsty strategy list                    # the strategies there are
target/release/norsty strategy test momentum           # a run on history, a try in the ledger
target/release/norsty strategy test momentum --set top=5   # another value of a setting, another try
target/release/norsty ingest minutes --top 100         # 5-minute bars, for strategies within the day
target/release/norsty strategy test first_half_hour --timeframe 15m
target/release/norsty paper plan momentum              # what it would hold today, nothing sent
target/release/norsty call                             # any reading method of the core, by name
target/release/norsty mcp --tier read                  # the MCP server for Claude
```

`tools/ci.sh` runs what CI runs: fmt, clippy with warnings denied, cargo-deny and
the unused-dependency check. [AGENTS.md](AGENTS.md) has the rules of the code for people and
their coding agents.

## Status

Norsty is an **MVP** (`0.1.0-mvp.13`): pre-1.0 software from one author, not notarised, with no
security review. It trades on **paper accounts only**, never with money, and only when you
switch it on. Alpaca is the only broker; US stocks only.

**Your data.** Norsty ships no market data and redistributes none: you download it with your
own Alpaca login. The demo's prices are synthetic; its company data is public SEC EDGAR data.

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
   accounts with simulated funds, and only when the user switches paper
   trading on. It is not designed, tested or intended for use with real money.

3. Data and results. The demonstration market and all screenshots use
   synthetic prices. Backtests, simulations and studies describe past or
   simulated conditions only. Past performance, simulated or actual, does not
   indicate or guarantee future results.

4. Language models. Output of language models may be
   inaccurate, inconsistent or manipulated. Findings produced by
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
  <sub>Built in Rust 🦀 · Strategies you can debug</sub>
</p>
