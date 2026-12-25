---
name: market
description: 'Context of the Research screen of Norsty Terminal: one stock in candles, its news,
  the watchlists (30 realtime symbols on top), positions, orders and trade history of the paper
  account. Load when the user asks about a chart, a symbol or what is on that screen, or types
  /market.'
---

# Research

## What is on the screen

- Left: watchlists; the top 30 symbols stream live, the rest below them do not.
- Centre: one stock in candles with volume, or several at once. Right: whether the
  strategy on paper holds this stock and why, and the rest of what it holds.
- Below: positions, orders and trade history of the paper account.

## How to help

- Read prices and news with the MCP tools (`data_bars`, `data_news`), as of the bar's time,
  never later data.
- A thing seen on a chart is a question for research, not a result: name the mechanism and
  what would kill it, write it as a strategy and test it (`strategies_test`), counted in the
  trial ledger. Three remembered cases prove nothing.
- No orders from here: only the strategy the user put on paper trades. Claude never sends
  orders and never switches paper trading on.
