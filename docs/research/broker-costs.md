# Costs and conditions of Alpaca for US stocks (2026-11)

What an order costs at Alpaca, for the backtest (`crates/norsty_backtest/src/costs.rs`) and
for sizing strategies. **Check them against your own contract.**

## Alpaca (US, individual account)

| Item | Default in the model | Notes |
|---|---|---|
| Commission, US stocks and ETFs | $0 | Commission-free API trading. |
| SEC fee (sells only) | **$20.60 per $1M of proceeds from 2026-04-04** | SEC fee rate advisory for fiscal 2026: $0.00 until 2026-04-03, $20.60 per $1M from 2026-04-04 until 60 days after the fiscal 2027 appropriation. Each fill takes the rate of its day, from 2015 on. |
| FINRA TAF (sells only) | **$0.000195 per share, max $9.79 per trade in 2026** | $0.000119 from 2012-07, $0.000130 in 2022, $0.000145 in 2023, $0.000166 in 2024 and 2025; $0.000232 from 2027. |
| CAT fee (buys and sells) | $0.000046 per share | Passed through per trade; sources quote 0.000003–0.000046. |
| Rounding | to $0.01 per fee | |
| Market data | IEX free; SIP with a paid plan |  |
| Short selling | easy-to-borrow only, margin account ≥ $2,000 | |
| Minimum deposit | none for individual accounts (US and non-US) | $2,000 is the margin threshold, not a deposit minimum. |
| Pattern day trader | **gone since 2026-06-04** (FINRA Rule 4210 amendments, Regulatory Notice 26-10): no $25,000 minimum, day trades not counted | Legacy API fields `pattern_day_trader`, `daytrade_count`, `daytrading_buying_power` removed by 2026-07-06. |
| Intraday margin | margin account with equity ≥ $2,000: up to 4x buying power intraday, 2x overnight (Reg T 50% initial); below $2,000: 1x, no margin, no shorts | Not modelled: a strategy uses its own sum, no margin. |
| Intraday margin call | a deficit (IMD) is due in 2 business days; unmet by the 5th: 90-day freeze on new debits and shorts; de minimis: under $1,000 or 5% of equity | Not modelled. |
| Margin interest | 6.50% a year (5.00% Elite), on the end-of-day debit, /360 | Intraday borrowing closed the same day costs nothing. Not modelled. |
| Cash account | no margin, no PDT; buys with settled cash only (sales settle T+1); 3 good faith violations in 12 months: 90 days settled cash only |  |
| Extended hours | limit orders, `extended_hours=true`, 4:00–20:00 ET | |

## What this means for strategies

- **Spread and slippage matter more than fees at Alpaca.** A backtest fills at the next open
  and takes 5 basis points a side by default (`Dealing::slippage_bps`).
- **Paper flatters**: it fills at the NBBO with no slippage, queue or size check, random
  partial fills, no dividends and no regulatory fees. Compare its fills with the plan's
  prices, not its profit with the backtest's.

Sources: [Alpaca regulatory fees](https://docs.alpaca.markets/docs/regulatory-fees),
[Alpaca support: regulatory fees](https://alpaca.markets/support/regulatory-fees),
[Alpaca blog: REG/TAF](https://alpaca.markets/blog/reg-taf-fees),
[SEC fee rate advisories](https://www.sec.gov/rules-regulations/fee-rate-advisories),
[FINRA member regulatory fees](https://www.finra.org/rules-guidance/rulebooks/corporate-organization/section-1-member-regulatory-fees),
[SR-FINRA-2020-032](https://www.finra.org/sites/default/files/2020-10/SR-FINRA-2020-032.pdf).
