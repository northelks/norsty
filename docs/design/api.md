# The API inventory (A0)

Sections 1 to 4 are the inventory as it was before `serve`; since A5 the Terminal calls
nothing but `norsty serve` (§5), and A7 removed `norsty feed`.

What the core says to its two clients today, before `norsty_proto` and `norsty serve`
(plan stage A). Three channels, three sets of shapes:

1. **One-shot processes**: the Terminal starts `norsty data …` (or `norsty kill|halt|resume|keys`)
   on a worker thread and reads its stdout as untyped JSON (`serde_json::Value`); an error
   is the last non-empty line of stderr. `hub::store_of` sends the agents' views
   (`DEMO_VIEWS` in `terminal/app/src/hub.rs`) to the demo store.
2. **The `feed` child**: `norsty feed`, commands on its stdin and events on its stdout, one
   JSON object a line, tagged by `k`. On the demo store it is `feed_demo.rs` (a played
   synthetic session plus the demo broker), otherwise Alpaca's stream (`feed.rs`).
3. **MCP**: `norsty mcp`, hand-written JSON-RPC 2.0 over stdio (`norsty_cli/src/mcp.rs`),
   `initialize`, `ping`, `tools/list`, `tools/call`; schemas written by hand as `json!`.

Since A1 every answer, feed message and error below has its type in `norsty_proto`
(`crates/norsty_proto/src/`: `data`, `agents`, `programs`, `gates`, `research`, `feed`,
`error`), with today's wire names and full-word Rust names. `tests/golden/` holds today's
answers from the demo store (arrays cut to three items; the company profile and the news
made up), and a test parses each into its type and writes it back unchanged. Where the table
below says `rows[…]` for assets and news, the wire says `items[…]`; the types are the
reference. Open payloads the core owns (a trace step's pattern, a gate's details, a fact's
value, eval and atlas reports, Alpaca's account objects) stay `serde_json::Value` until
their producer moves into `norsty_api` (A2).

## 1. The Terminal's one-shot calls

Every place that starts `norsty`. *Method* is the name the call becomes in `serve` (A3).

| # | Call site | Command | Answer (top-level keys) | Method |
|---|---|---|---|---|
| 1 | `hub.rs` `ensure_demo` | `data demo-ensure DIR` | exit status only | `data.demo_ensure` |
| 2 | `hub.rs` names | `data assets SYM --limit 1` | `rows[{symbol,name,exchange,…}]` | `data.assets` |
| 3 | `hub.rs` news | `data news SYM --limit 300` | `rows[{t,headline,source,url,…}]` | `data.news` |
| 4 | `hub.rs` (twice) | `data status` | `{ok, error?, account?, …}` | `data.status` |
| 5 | `hub.rs` bars | `data bars SYM [--refresh]` | `{d:{t,o,h,l,c,v}, m:{…}, refresh?:{error}}` | `data.bars` |
| 6 | `hub.rs` agents | `data agents` | `{rows[…]}` the roster | `agents.roster` |
| 7 | `hub.rs` log | `data log --limit 120` | `{rows[{at,kind,who,text,…}]}` | `agents.log` |
| 8 | `hub.rs` views | `data programs`, `data autonomy`, `data theses` (every 15 s) | each its own object | `programs.list`, `autonomy.status`, `theses.list` |
| 9 | `company.rs` | `data news SYM --limit 150 [--refresh]` | as 3 | `data.news` |
| 10 | `company.rs` | `data company SYM [--refresh]` | `{profile, filings[…]}` | `data.company` |
| 11 | `scenarios.rs` | `data scenarios` | `{rows[…]}` | `gates.scenarios` |
| 12 | `sim.rs` | `data sim SYM` | `{trades, equity, …}` | `gates.simulation` |
| 13 | `shadow.rs` | `data shadow SYM` | `{rows[…]}` | `gates.shadow` |
| 14 | `search.rs` | `data search SYM` | `{hits[…]}` | `search.shapes` |
| 15 | `research.rs` tools | `data atlas`, `data ledger`, `data evals`, `data memory`, `data ladder SYM` | each its own object | `research.atlas`, `research.ledger`, `agents.evals`, `agents.memory`, `pnf.ladder` |
| 16 | `detail.rs` | `data decisions SYM --limit 300` | `{rows[{at,…}]}` (the log filtered) | `agents.log` with `symbol` |
| 17 | `agents.rs` | `data log --limit 800` | as 7 | `agents.log` |
| 18 | `program.rs` | `data program NAME SYM` | `{source, versions, diff[…], gates, …}` | `programs.show` |
| 19 | `pick.rs`, `watch.rs` | `data assets Q --limit 8` | as 2 | `data.assets` |
| 20 | `data.rs` download | `data get KIND SYM [--tf] [--from --to]` (also month by month) | `{rows, bytes, …}` | `data.get` (progress, cancel) |
| 21 | `data.rs` store | `data list [SYM]` | `{symbols[…]}` / `{months[…]}` | `data.list` |
| 22 | `data.rs` remove | `data rm KIND SYM [--from --to]` | `{removed}` | `data.remove` |
| 23 | `agents.rs` signal | `kill PID --signal SIG` (agents' store) | last stdout line | `runtime.kill` |
| 24 | `shell.rs` kill switch | `halt --all --reason …` / `resume --all --typed "RESUME ALL"` | exit status | `orders.halt`, `orders.resume` (tier `never` in MCP) |
| 25 | `settings.rs` | `keys set NAME` (value on stdin) | exit status | `keys.set` (Terminal only) |

The plan counted 22 call sites; walking them gives 25 places (several reuse one command),
14 distinct `data` sub-commands and 4 other commands. The `data` sub-commands
`demo`, `demo-sec`, `get company|edgar` and the `refresh` paths are reached from the CLI only.

## 2. The `feed` child

Commands (Terminal → feed, one object a line):

| Command | Shape | Meaning |
|---|---|---|
| realtime | `{"realtime": [SYM…]}` | the symbols to stream trades and bars for |
| snapshots | `{"snapshots": [SYM…]}` | one snapshot each, now |
| movers | `{"movers": true}` | the day's movers |

Events (feed → Terminal), tagged by `k`:

| `k` | Fields | Source | Notification in `serve` |
|---|---|---|---|
| `t` | `s, p, z, t` (trade; `t` seconds as f64) | both | `market.trade` |
| `b` | `s, t, o, h, l, c, v` (minute bar) | both | `market.bar` |
| `snap` | `s, px, prev, open, high, low, vol, prev_vol, bid, ask, t` (`t` an RFC 3339 string in live, absent in demo) | both | `market.snapshot` |
| `movers` | `day, m15, volume` | both | `market.movers` |
| `account` | `account{…}` (Alpaca's account object, strings for numbers) | both | `paper.account` |
| `positions` | `list[…]` (Alpaca's position objects) | both | `paper.positions` |
| `orders` | `list[…]` (Alpaca's order objects) | both | `paper.orders` |
| `stream` | `state (off, live, error, …), detail, demo?` | both | `market.stream` |
| `session` | `from` (the demo session's first minute) | demo | `market.session` |
| `realtime` | `symbols[…]` (the acknowledged set) | both | answer to `market.realtime` |
| `error` | `what, detail` | both | a typed error on the request, or `log.error` |

## 3. MCP tools (`norsty mcp`)

| Tool | Source | Rights tier (A4) |
|---|---|---|
| `pnf_reading`, `pnf_scan` | `mcp.rs` | read |
| `run_trace`, `explain_decision` | `mcp.rs` | read |
| `runtime_ps`, `journal_list`, `journal_show` | `mcp.rs` | read |
| `memory_facts`, `memory_recall` | `mcp.rs` | read |
| `runtime_spawn`, `runtime_kill` | `mcp.rs` | control |
| `validate_dsl`, `compile_dsl`, `simulate_dsl`, `get_pf_sequence` | `programs_cmd.rs` | read |
| `program_list`, `program_show` | `programs_cmd.rs` | read |
| `program_submit`, `program_gate` | `programs_cmd.rs` | control |
| `read_chart`, `classify_pattern`, `describe_column`, `explain_signal`, `review_trade`, `draft_finding`, `critique_study`, `find_weakness`, `news_context`, `write_program`, `write_lesson` | `norsty_agents::functions` (each `lfn` as a tool, schema from `schemars`) | control (they spend the subscription) |

No tool sends an order or switches the autonomous mode; A4 keeps it so with a test.

## 4. Where shapes repeat or differ

- **Bars** come in three shapes: columns `{t:[…],o:[…],…}` from `data bars`, one object
  `{k:"b",s,t,o,h,l,c,v}` from the feed, and `norsty_core::Bars` inside the core. One
  `proto::Bars` (columns) and one `proto::Bar`.
- **Time** comes as epoch seconds (`i64` in bars, `f64` in trades), RFC 3339 strings
  (`snap.t` in live, Alpaca's objects) and `YYYY-MM-DD` (MCP arguments). The Terminal parses
  RFC 3339 by hand (`world.rs` `ts()`) although `jiff` is in its tree. `proto` keeps epoch
  seconds as `i64` on the wire and dates as `jiff::civil::Date` strings in arguments.
- **Numbers as strings**: Alpaca's account and position objects carry numbers as strings;
  `world.rs` `f()` turns any unreadable field into `0.0` and `fo()` then reads an honest
  `0.0` as missing (a flat position's P&L, a zero cash balance). `proto` parses them once
  into `f64` (or `Option<f64>`) at the edge, so `0.0` and missing stay different.
- **Errors**: one-shot calls give the last stderr line, the feed gives `{k:"error"}`, MCP
  gives `isError` content. `serve` gives JSON-RPC errors with a typed `data`
  (`proto::ErrorKind`: `NotFound`, `BadArgument`, `NoKeys`, `Network`, `Refused`,
  `Internal`).
- **Rows**: the agents' views (`log`, `decisions`, `agents`, `scenarios`, `shadow`) wrap a
  list in `{rows:[…]}` with a different row each; `program`/`programs`/`theses`/`autonomy`
  return bare objects. `proto` gives each its own type.
- **The same view twice**: `data log` and `data decisions` are one function
  (`Api::log`) with a symbol filter; `data news` serves the hub and the Company
  window with different limits; `data assets` serves three places.
- **Stores**: which store a call reads is decided in the Terminal (`DEMO_VIEWS`, the
  `NORSTY_DATA` variable); in `serve` the store is the server's, fixed at start.
- **MCP and the Terminal overlap** on programs (`program_list`/`program_show` against
  `data programs`/`data program`), the runtime (`runtime_kill` against `kill`), and memory
  (`memory_facts` against `data memory`), with different shapes for the same data.

## 5. `norsty serve` (A3)

JSON-RPC 2.0 over stdio, one message a line; the store is the server's, fixed at its
start. Every method is in one table (`crates/norsty_cli/src/serve/methods.rs`) with a
rights tier (`read`, `control`, `never`) and the schema of its arguments, generated from
their `norsty_proto` type (`params`, `tools`); `serve.methods` lists them.

- **Calls** run each on its own thread; replies come as calls finish, matched by `id`.
- **Errors** carry their kind in `error.data` (`proto::Error`): `bad_argument` is
  -32602, `cancelled` -32800, every other kind -32000; no JSON is -32700, an unknown
  method -32601.
- **The feed** starts on the first `market.realtime`, `market.snapshots` or
  `market.movers` (each answers `{}`); its events come as notifications named in §2
  (`market.trade`, `market.bar`, …, `paper.account`, `log.error`), their fields as in the
  feed without `k`.
- **Long work**: `data.get` sends `serve.progress {id, done, total, piece}` after each
  month (a year of daily bars); the client's notification `serve.cancel {id}` stops it
  before the next piece, and the call answers `cancelled`, keeping what came.
- No method sends an order or switches the autonomous mode; the kill switch and the keys
  are `never`, for the Terminal only.

## 6. MCP on the same table (A4)

`norsty mcp [--tier read|control]` lists `serve`'s methods as tools: a tool is named after
its method with `_` for `.` (`pnf.reading` is `pnf_reading`, `dsl.validate` is
`dsl_validate`), its schema is the method's. `read` methods are always there; `control`
ones and the `lfn_<name>` functions only at the `control` tier (the default); `never`
methods and the Terminal's own (`market.*`, `data.demo_ensure`) never. The names of §3
before A4 (`run_trace`, `validate_dsl`, `get_pf_sequence`, `program_*`) are gone. A test
holds that no tool sends an order, switches the autonomous mode or touches the kill switch
or the keys.
