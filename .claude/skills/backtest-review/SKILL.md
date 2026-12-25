---
name: backtest-review
description: 'Checklist for judging a backtest result: overfitting, costs, trade count,
  drawdown against buy and hold. Load before saying a strategy works.'
---

# Reviewing a backtest

1. Fewer than 30 trades: the numbers are noise. Say so.
2. Compare with the group in equal parts, which every test shows beside the strategy: return,
   Sharpe, deepest fall.
3. Costs: rerun at 5 and 10 bps. A result that disappears at 10 bps is not a result.
4. Neighbours: the best parameter set should have good neighbours on the grid. A lone peak
   is overfitting.
5. Split the period in halves; the edge should exist in both.
6. The group holds the stocks that later left the exchange, but a stock whose ticker a fund
   took over since is missing. Look at the names the profit came from.
