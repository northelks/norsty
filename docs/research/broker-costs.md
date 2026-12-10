# Costs and conditions of Alpaca for US stocks (2026-11)

What an order costs at Alpaca, for the emulator (`crates/norsty_emu/src/costs.rs`) and
for sizing strategies. The numbers below are the defaults of the cost model and can be changed in
`data/emu/costs.json` without touching code. **Check them against your own contract.**

## Alpaca (US, individual account)

| Item | Default in the model | Notes |
|---|---|---|
| Commission, US stocks and ETFs | $0 | Commission-free API trading. |
| SEC fee (sells only) | **$20.60 per $1M of proceeds from 2026-04-04** (model still has $0, see emu-brokers-plan D) | SEC fee rate advisory for fiscal 2026: $0.00 until 2026-04-03, $20.60 per $1M from 2026-04-04 until 60 days after the fiscal 2027 appropriation. Set `sec_per_million`. |
| FINRA TAF (sells only) | $0.000166 per share, max $8.30 per trade | Deducted from the proceeds. |
| CAT fee (buys and sells) | $0.000046 per share | Passed through per trade; sources quote 0.000003–0.000046. |
| Rounding | to $0.01 per fee | |
| Market data | IEX free; SIP with a paid plan | The emulator prices fills from the best bid/ask it gets. |
| Short selling | easy-to-borrow only, margin account ≥ $2,000 | |
| Minimum deposit | none for individual accounts (US and non-US) | $2,000 is the margin threshold, not a deposit minimum. |
| Pattern day trader | **gone since 2026-06-04** (FINRA Rule 4210 amendments, Regulatory Notice 26-10): no $25,000 minimum, day trades not counted | Legacy API fields `pattern_day_trader`, `daytrade_count`, `daytrading_buying_power` removed by 2026-07-06. |
| Intraday margin | margin account with equity ≥ $2,000: up to 4x buying power intraday, 2x overnight (Reg T 50% initial); below $2,000: 1x, no margin, no shorts | The emulator refuses an entry beyond 4x (or 1x) of equity, counting positions at cost and working entry orders. The end-of-day 2x check and margin calls are not emulated yet. |
| Intraday margin call | a deficit (IMD) is due in 2 business days; unmet by the 5th: 90-day freeze on new debits and shorts; de minimis: under $1,000 or 5% of equity | Not emulated. |
| Margin interest | 6.50% a year (5.00% Elite), on the end-of-day debit, /360 | Intraday borrowing closed the same day costs nothing. Not emulated yet. |
| Cash account | no margin, no PDT; buys with settled cash only (sales settle T+1); 3 good faith violations in 12 months: 90 days settled cash only | The emulator refuses buys beyond settled cash. |
| Extended hours | limit orders, `extended_hours=true`, 4:00–20:00 ET | |

## What this means for strategies

- **Spread and slippage matter more than fees at Alpaca**: the emulator fills market orders
  at the ask (buys) or bid (sells), plus `slippage_bps` (default 2 bps), never at the mid.
- **Backtests** use `cost_bps` per side (default 2 bps).

## Stages before real money (2026-11-22)

1. Backtest on history (Backtesting tab).
2. **Emulated live** (`alpaca_live_emu`): Alpaca's live data, orders kept in the local
   ledger, filled by the emulator when the market reaches them, with these costs.
3. **Alpaca paper**, orders mirrored to the emulator: checks that Alpaca accepts and fills
   the orders as expected. Paper fills at the NBBO with no slippage, no queue, no size
   check, random partial fills, no dividends and no regulatory fees, so its P&L flatters;
   the emulator stays the measure of money.
4. Real live orders: not allowed yet.

Sources: [Alpaca regulatory fees](https://docs.alpaca.markets/docs/regulatory-fees),
[Alpaca support: regulatory fees](https://alpaca.markets/support/regulatory-fees),
[Alpaca blog: REG/TAF](https://alpaca.markets/blog/reg-taf-fees).

