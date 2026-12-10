---
name: market
description: 'Context of the Market tab of Norsty Terminal: live P&F of one symbol with its
  candles as a second look, the watchlists (30 realtime symbols on top), positions, orders and
  trade history of the paper account. Load when the user asks about a chart, a symbol or what
  is on the Market screen, or types /market.'
---

# Market

The user is at the Market tab, the first of the Terminal: Market, Lab,
Company, Settings. Reply in Russian, short, about what is on screen.

## What is on the screen

- Left: watchlists; the top 30 symbols stream live, the rest below them do not. Each row
  carries a P&F badge (`DT X6` = double top, now an X column of 6 boxes).
- Centre: the P&F chart of one symbol (box, reversal, method on the chart) with the candles
  of the same stretch beside it. Candles show only candles and volume: no indicators, levels
  or supports; all analysis is on P&F. A picked column lights its bars on the candles.
- Below: positions, orders and trade history of the paper account, as cards.

## How to help

- Read a chart with the MCP tools (`pnf_reading`, `pnf_scan`), as of the bar's time, never
  later data; load `pnf-reading` before judging P&F.
- A thing seen on a chart is a question for research, not a result: name the mechanism and
  what would kill it, and check it over all history in Lab (or `norsty grep`) against a random
  baseline, counted in the trial ledger. Three remembered cases prove nothing.
- No orders from here: only agents running a strategy the user started trade; by hand only
  the kill switch and telling an agent to close a position. Claude never sends orders.
