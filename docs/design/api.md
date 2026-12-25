# The interface: `norsty serve`

One interface for the Terminal and for Claude: every answer, feed message and error has its
type in `norsty_proto`, every call is a method of `Api` (`crates/norsty_cli/src/api/`).

## 1. Calls

JSON-RPC 2.0 over stdio, one message a line; the store is the server's, fixed at its
start. `norsty_proto::methods` pairs every method's name with the type of its question and
of its answer; the server's table (`crates/norsty_cli/src/serve/methods.rs`) and the
Terminal's calls are both written over those pairs, so a mismatch does not compile. The
table adds a rights tier (`read`, `control`, `never`) and a summary; `serve.methods` lists
it with the schema of each question. `norsty call METHOD JSON` runs one `read` method from
the command line.

- **Calls** run each on its own thread; replies come as calls finish, matched by `id`.
- **Errors** carry their kind in `error.data` (`proto::Error`): `bad_argument` is
  -32602, `cancelled` -32800, every other kind -32000; no JSON is -32700, an unknown
  method -32601.
- **The feed** starts on the first `market.realtime`, `market.snapshots` or
  `market.movers` (each answers `{}`); its events come as the notifications of section 2.
- **Long work**: `data.get` sends `serve.progress {id, done, total, piece}` after each
  month (a year of daily bars); the client's notification `serve.cancel {id}` stops it
  before the next piece, and the call answers `cancelled`, keeping what came.
- No method sends an order or switches paper trading on; the kill switch and the keys
  are `never`, for the Terminal only.

Conventions: epoch seconds as `i64` in bars and milliseconds in fields named `_ms`; dates as
`YYYY-MM-DD` strings in arguments; numbers are numbers, also in the paper account, where
Alpaca writes strings.

Strategies and agents, beside the plain lists:

| Method | Tier | What it answers |
|---|---|---|
| `strategies.code` | read | a strategy's files with their steps by line, the constants of its own file, ideas to try, whether its file is ahead of what runs; `source` is the user's folder, for a strategy of theirs |
| `strategies.new` | never | makes a file for a strategy of the user's own in their folder, from a pattern or a built-in one |
| `strategies.write` | never | writes one setting's usual value, or a constant, into a strategy of the user's own |
| `strategies.test` | control | a run; `settings` turns its numbers, `ask` lets it ask function agents what is not answered yet; without `ask` it answers `not asked yet: ...`; over MCP the figures and the newest decision in place of the whole run |
| `strategies.decision` | control | one decision of a test by its day, with the fills up to the next; the test's own arguments and `date` |
| `agents.functions` | read | the function agents: types, model, who calls them |
| `agents.detail` | read | one agent or function agent: role, steps, limits, strategies, newest answers |
| `agents.set` | never | the user's words and limits for one agent |

## 2. The feed

Its events are `norsty_proto::feed::Event`, each a notification with one name from the feed
to the Terminal. The live feed and the demo's played session send the same ones.

| Notification | `params` |
|---|---|
| `market.trade` | `s, p, z, t` (`t` seconds with a fraction) |
| `market.bar` | `s, t, o, h, l, c, v`: a finished minute |
| `market.snapshot` | `s, px, prev, open, high, low, vol, prev_vol, bid, ask, t`; what is not known is absent |
| `market.movers` | `day, m15, volume` |
| `market.realtime` | `symbols`: the set now on the stream |
| `market.stream` | `state` (`live`, `reconnecting`, `error`, `off`), `detail`, `demo` |
| `market.session` | `from`: the demo's session starts again, its minutes from here on go |
| `paper.account` | the paper account |
| `paper.positions` | `list` |
| `paper.orders` | `list`, newest first |
| `log.error` | `what, detail` |

## 3. MCP on the same table

`norsty mcp [--tier read|control]` lists the same methods as tools: a tool is named after its
method with `_` for `.` (`data.bars` is `data_bars`), its schema is the method's. `read`
methods are always there; `control` ones and the `lfn_<name>` functions only at the `control`
tier (the default); `never` methods and the Terminal's own (`market.*`, `data.demo_ensure`)
never. No tool sends an order, switches paper trading or touches the kill
switch or the keys.

An answer comes once, as text. Where the whole one is too large for a model, the table's entry
shortens it for MCP (`in_brief`).
