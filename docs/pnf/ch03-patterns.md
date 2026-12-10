# Chapter 3: patterns and signals

## What the chapter asks for

- Every signal is demand beating supply or the reverse: an X above an earlier X column
  (buy), an O below an earlier O column (sell). Everything else is read around that.
- 3-box charts can be read objectively; 1-box charts show more detail and need judgement.
- Double top and bottom: the X breaks the previous X (the O the previous O). Continuation
  when it goes the way of the signal before, reversal when it turns against it; reversals
  deserve more caution.
- Triple and wider tops and bottoms: the breakout clears two or more earlier columns at the
  same level; the more often a level held, the stronger its breakout.
- "Look left": a breakout that still has earlier columns at or above its level to the left
  is weaker and may be ignored inside a larger pattern.
- Sloping sides hint at the direction before the breakout: rising bottoms (upside triangle),
  falling tops (downside triangle), both (symmetrical). The signal is still the breakout.
- Catapult (3-box): a triple or wider breakout of one to three boxes, a pullback into the
  pattern without an opposite signal, then a breakout beyond the first one.
- Traps: a signal reversed by the opposite signal; broadening patterns keep reversing.
- Shakeout: the first sell in a new bull trend, often to be ignored (needs the trend lines
  of chapter 4).
- Bearish (bullish) pattern reversed: lower highs and lower lows (higher highs and higher
  lows) broken by a buy (a sell); no fixed number of columns.
- High and low poles: a column well beyond the earlier ones (at least three boxes, better
  more than five), then a column back past half of it. Opposing poles close together
  strengthen the second.
- 1-box charts: continuation patterns are semi-catapults, reversals fulcrums; a breakout
  above the highest X of the congestion to its left, graded by the width of that congestion.
- Congestion and fulcrums are read from where the activity sits (rows with the most boxes)
  and from the shape of the base; the chapter treats them as judgement, not rules.

## How `norsty_pnf::patterns` does it

`find(chart, rules)` returns `Event`s in the order they became known. Each event names its
`Pattern`, its `Side`, the column and level of its trigger box and the `bar` that filled
that box.

- `breakouts`: double, triple and multiple tops and bottoms on charts with a reversal of two
  or more, with `Context` against the previous basic signal (our objective reading of
  continuation and reversal), the `Triangle` of the three bottoms and two tops before the
  breakout, and `resistance_left`, the distance to the nearest earlier column that still
  reaches the trigger level.
- `catapults`, `traps` (the opposite signal within three columns, nothing its way between),
  `reversed` (at least five columns of lower highs and lower lows by default), `poles`
  (at least three boxes beyond the previous column of the kind; the event is the box that
  passes half of the pole, rounded up: ten Xs give the pole at the fifth O).
- `semi_catapults` on 1-box charts: every breakout of a congestion bounded by a column that
  reaches further; a column may break a narrow congestion first and a wider one later. A
  one-step-back column also offers its lone mark of the other kind.
- `Rules` holds the tunable thresholds with the book's defaults.

## Tests

- `tests/patterns.rs`: one synthetic close series per figure of the chapter (continuation
  double top and bottom, triple and multiple tops, an upside triangle, a catapult and its
  failure into a trap, a bull trap that broadens, a bearish pattern reversed, high poles at
  the half of eight and ten boxes, a 1-box semi-catapult).
- A property test that the events of the chart of the first `n` bars are exactly the events
  of the whole chart known before bar `n`. It found two real faults while writing: a
  one-step-back column hiding the breakout of its lone mark, and a column breaking out of a
  narrow congestion before a wider one.

## Left for later chapters

Shakeouts are in `trendlines` (chapter 4). Fulcrums and congestion activity come with the
activity histograms of chapter 10. Counts from patterns are chapter 5.
