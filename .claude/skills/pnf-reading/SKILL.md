---
name: pnf-reading
description: 'How to read a Point & Figure chart in this terminal: columns, double
  tops and bottoms, triple tops, the 45-degree trend lines and the box and reversal
  choice. Load before judging a P&F chart.'
---

# Reading Point & Figure

- A column of X is rising demand, a column of O is falling. A new column starts only after
  the price moves `reversal` boxes the other way, so noise below that is ignored.
- Double top: an X column rises one box above the previous X column. Double bottom: an O
  column falls one box below the previous O column. Triple top/bottom: the same against two
  earlier columns; stronger.
- Bullish support line: 45 degrees up from the lowest O. While price holds above it the
  trend is up. Bearish resistance line: 45 degrees down from the highest X.
- Count of columns along a congestion row gives a target (horizontal count):
  boxes = columns x reversal, measured from the row.
- Box size: on daily bars 1-2 % (log scale) for liquid large caps; on 5 m bars 0.25-0.5 %.
  Say which box and reversal you used.

Always use `get_pnf` with an explicit `box`, `reversal` and `method`, and quote the dates
of the columns you talk about.
