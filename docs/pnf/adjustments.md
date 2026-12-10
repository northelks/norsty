# Splits and dividends

A split moves every past price and so every box level built before it. On a fixed box the
history shrinks by the ratio; on a percentage box it shifts by `ln(ratio) / ln(1 + box)`
levels, rarely a whole number, so box edges fall elsewhere and columns can change. Raw
prices are worse: a 2-for-1 split reads as a halving and draws a crash that never happened.

The choice (`norsty_pnf::adjust`):

- Charts use split-adjusted prices, adjusted only for the splits known at the bar being
  read. `as_known_at(prices, splits, t)` gives the history a chartist had at bar `t`;
  `segments(splits, bars)` gives the ranges between splits over which one adjusted series
  holds, so a backtest rebuilds a chart once per split.
- The store's `Adjust::Split` adjusts for every split known today, which is right for
  looking at a chart now and for the Terminal, and wrong for a backtest that crosses a
  split: the backtest (P4) takes raw bars and the split list and uses `as_known_at`.
- Dividends are not adjusted on charts. Strategy returns count them separately (P4).

Tests: `tests/adjust.rs` (a split applied only once known, the false crash of raw prices,
segments, the fractional shift on a percentage box).
