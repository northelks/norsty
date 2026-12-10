# Alpaca API map

Checked 2026-11-10 against docs.alpaca.markets and alpaca.markets/data. "Not confirmed" = the
pages read did not state it.

## Plans (market data)

| | Basic (free) | Algo Trader Plus ($99 / month) |
|---|---|---|
| Stock feed | IEX only | all US exchanges (SIP) |
| Historical bars | since 2016, **not the latest 15 minutes** | no restriction |
| Historical REST calls | 200 / min | 10,000 / min |
| WebSocket symbols | 30 | unlimited |

- A delayed SIP stream exists for the free plan at `v2/delayed_sip` (15 minutes).
- WebSocket connections per plan: not confirmed; the streaming page says the limit is 1 "in many
  subscriptions", error 406 "connection limit exceeded", error 405 "symbol limit exceeded".
- Sources: <https://docs.alpaca.markets/docs/about-market-data-api>,
  <https://docs.alpaca.markets/docs/historical-stock-data-1>, <https://alpaca.markets/data>

**For us:** the feed is one config flag (`iex` -> `sip`), and request limits go to config:
200 / min now, 10,000 / min after the upgrade. On the free plan the watchlist stream is capped at
30 symbols, so the universe view has to stay on local bars.

## Paper trading

- Base URL `https://paper-api.alpaca.markets`, separate keys, starting balance $100k.
- Not simulated: dividends, market impact, slippage, queue position, price improvement, fees.
  Orders fill only when marketable; 10% of the time the fill is partial with a random size.
- Paper-only accounts get IEX data.
- Source: <https://docs.alpaca.markets/docs/paper-trading>

**For us:** paper results flatter the strategy. Costs and slippage must come from our own model.

## Orders

- Types: market, limit, stop, stop_limit, trailing_stop.
- Classes: bracket, oco, oto (documented).
- Time in force: day, gtc, opg, cls, ioc, fok. GTC orders are cancelled 90 days after creation.
- Whole shares: day and gtc for all four basic types; ioc, fok, opg, cls for market and limit only.
- Fractional: the pages disagree (one table allows day orders of all four types, another page
  says market only). Our client sends fractional quantity only as a market day order.
- Extended hours: `extended_hours: true`, limit orders with day or gtc only, not with brackets.
  Sessions: pre-market 4:00-9:30 ET, after-hours 16:00-20:00 ET, overnight 20:00-4:00 ET.
- Prices: at most 2 decimals at or above $1.00, 4 below.
- Trailing stop: `trail_price` or `trail_percent`, day or gtc, does not trigger outside regular hours.
- Notional orders cannot be replaced.
- Statuses: new, partially_filled, filled, done_for_day, canceled, expired, replaced,
  pending_cancel, pending_replace; less common: accepted, pending_new, accepted_for_bidding,
  stopped, rejected, suspended, calculated.
- `client_order_id`: a client-provided unique id, at most 128 characters.
- Source: <https://docs.alpaca.markets/docs/orders-at-alpaca>

## Streams

- Market data: `wss://stream.data.alpaca.markets/v2/{iex|sip|delayed_sip}`; test stream
  `.../v2/test` with the symbol `FAKEPACA` (works outside market hours). Channels: trades, quotes,
  bars, updatedBars, dailyBars, statuses, lulds, plus imbalances, corrections, cancelErrors.
  Authentication must happen within 10 seconds.
- News: `wss://stream.data.alpaca.markets/v1beta1/news`, channel `news`. REST path, history depth
  and plan: not confirmed.
- Trading stream: `wss://paper-api.alpaca.markets/stream`, stream name `trade_updates`. Checked on
  the paper account on 2026-11-10: `{"action":"auth","key":..,"secret":..}` is answered with
  `{"stream":"authorization","data":{"status":"authorized"}}`, then
  `{"action":"listen","data":{"streams":["trade_updates"]}}` with `{"stream":"listening",..}`.
  The paper host sends JSON in binary frames (the documentation says the same; MessagePack is
  available with the header `Content-Type: application/msgpack`).
  Events, from the documentation: common `new`, `fill`, `partial_fill`, `canceled`, `expired`,
  `done_for_day`, `replaced`; less common `accepted`, `rejected`, `pending_new`, `stopped`,
  `pending_cancel`, `pending_replace`, `calculated`, `suspended`, `order_replace_rejected`,
  `order_cancel_rejected`. `fill` and `partial_fill` carry `timestamp`, `price`, `qty` and
  `position_qty`; `canceled`, `expired`, `replaced` and `rejected` carry `timestamp`. A real
  event has not been seen on the wire yet, because no order has been sent.
  <https://docs.alpaca.markets/docs/websocket-streaming>
- Trading API rate limit: 200 requests a minute per account, status 429 on excess (support
  article of December 2022). <https://alpaca.markets/support/usage-limit-api-calls>
- `client_order_id` is at most 128 characters. Order classes: `simple`, `bracket`, `oco`, `oto`,
  `mleg`; a bracket takes `take_profit.limit_price` and `stop_loss.stop_price` (optionally
  `stop_loss.limit_price`). <https://docs.alpaca.markets/reference/postorder>
- News REST: `GET https://data.alpaca.markets/v1beta1/news`, `limit` 1 to 50 (default 10). On
  our free plan it answered on 2026-11-10 with articles back to January 2020 and a limit of 200
  requests a minute in the response headers; the documented history depth: not stated.
  <https://docs.alpaca.markets/reference/news-3>
- Sources: <https://docs.alpaca.markets/docs/streaming-market-data>,
  <https://docs.alpaca.markets/docs/real-time-stock-pricing-data>,
  <https://docs.alpaca.markets/docs/streaming-real-time-news>

## Not confirmed yet

REST paths of assets, watchlists, calendar, corporate actions and account activities (the client
uses the paths that answered on the paper account: `/v2/account`, `/v2/clock`, `/v2/positions`,
`/v2/orders`, `/v2/account/portfolio/history`); WebSocket connections per plan; how far back
news history goes.
