---
name: backtest-review
description: 'Checklist for judging a backtest result: overfitting, costs, trade count,
  drawdown against buy and hold. Load before saying a strategy works.'
---

# Reviewing a backtest

1. Fewer than 30 trades: the numbers are noise. Say so.
2. Compare with `buy_hold` on the same symbols and period: return, max drawdown, exposure.
3. Costs: rerun at 5 and 10 bps. A result that disappears at 10 bps is not a result.
4. Neighbours: the best parameter set should have good neighbours on the grid. A lone peak
   is overfitting.
5. Split the period in halves; the edge should exist in both.
6. Report the median over symbols, not the best symbol.
