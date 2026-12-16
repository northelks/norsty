# Chapter 9: market breadth

## What the chapter asks for

- Breadth counts how many constituents of an index meet a condition. With P&F the
  condition is clear: is the chart bullish? Use 3-box charts with one percentage box for
  every constituent, and the members as they were on each day, not today's list.
- Bullish Percent: the share of constituents whose most recent signal, however old, is a
  double-top buy. Turning a chart from bearish to bullish takes at least five boxes on
  a 3-box chart, so the line moves on real reversals.
- Read it by zones: above 70 overbought (a strong trend may stay there for long), below 30
  oversold (usually brief, and a return above 30 is a strong sign), 50 the line between
  bull and bear. The strongest change runs from below 30 through 50 to 70 without pause,
  and the mirror. Divergence from the index between 30 and 70 warns of weakness.
- As a P&F chart (box of a few points, 3-box): a column of Xs is a bull status, of Os a
  bear status. A rise from below 30 is an alert, a rise through 50 or a double-top below 50
  confirms; double-bottom sells above 70 call for taking profits.
- Bullish Trend Percent: the share above their 45° bullish support line; calmer than
  Bullish Percent because trends outlast signals; above 70 a strong bull trend.
- X-Column Percent: the share whose current column is Xs; the quickest of the three.
- Breadth points at which side to shop on (buys or sells), not at when to trade the index.

## How `norsty_pnf::breadth` does it

- `Constituent` holds a chart, its chapter-3 events and chapter-4 main lines on bar
  numbers shared by the index, and the bars over which it was a member.
- `line(constituents, measure, bars)`: per bar, the percentage of members with a state that
  are bullish, for `BullishPercent`, `BullishTrendPercent` or `XColumnPercent`; members with
  no signal, line or column yet are left out. Each state uses only what was known by the
  bar.
- `zone` and `crossings` read the 30, 50 and 70 levels; the P&F of the line is
  `indicators::chart` with the patterns of chapter 3.

## Tests

`tests/breadth.rs`: Bullish Percent from the last signal, membership bounds, X-Column
Percent, Bullish Trend Percent, zones and crossings.

## Left for later

Running it over S&P 500 members with the member history, and the breadth panel, are P4
and P5. The member history needs a source we have not chosen yet (Alpaca has no index
membership).

## Sensitivity, its own chart, divergence, survivorship (B8)

`Constituent::drawn` draws a member on the chapter's terms (3-box, log scale) with the box
the line is to have: a smaller box reverses members' signals more often and the line moves
quicker. `breadth::chart` draws a line as a P&F chart of its own, a points box on the 0..100
scale. `divergences` warns when the index makes a new high (low) over a window while the
line, in the 30 to 70 area, stays below (above) where it stood at the index's previous one.
Every line carries its `Survivorship`: ours is `Biased`, our own universe chosen as it is
now (the user's decision, 2026-12-15: no source of membership history).

