# Chapter 7: P&F charts of indicators

## What the chapter asks for

- Any line can be drawn as P&F, but P&F lives on reversals: smoothed lines (moving
  averages, MACD) give long columns and say nothing new.
- Relative strength (a stock over its benchmark) is the most useful. Normalise it to 100
  at a base date so a universe starts together and compares directly (113 means 13% better
  than the benchmark since then). Use the same percentage box as the price chart. Read it
  like price: above a bullish support line accumulate on price buy signals, below a bearish
  resistance line dispose on price sell signals; broken internal lines mean stop adding.
- On-balance volume is cumulative and suits P&F; its rising trend shows accumulation. Its
  values have no meaningful percentage changes, so take a box of about 1% of its range.
- Unsmoothed oscillators (RSI, momentum, CCI) work on a fixed box such as 1 point by 3;
  counts mean little on a bounded scale, divergences are easier to see.
- Counts on indicators give a level to watch, not a value.

## How `norsty_pnf::indicators` does it

- `relative_strength(a, b, base)`, `obv(close, volume)`, `momentum(close, n)`; RSI is in
  `ta`.
- `range_box(values, bar, pct)`: a box from the range known up to a bar.
- `chart(values, box, reversal, scale)`: a close-only chart of the line that skips its
  warm-up, carries later gaps forward, and keeps the price series' bar numbers, so patterns,
  lines and counts of the other modules work on it unchanged.

## Tests

`tests/indicators.rs`: normalised relative strength, OBV, its range box from known bars
only, momentum, and an indicator chart whose columns and fills keep the price bars.

## Left for later

The relative-strength matrix and sector rotation stay an idea (plan §4); reading a stock's
RS chart next to its price chart is the Terminal's (P5).

## Reading RS beside the price (B6)

`reading::read_with_relative(price, relative, rules)` reads the price chart and its
relative-strength chart (from `indicators::chart`) the same way, lines, signals, stance and
counts (RS targets) on each; `Readings::agree` says whether both stand on the same side, the
chapter's stronger case.

