# Chapter 2: characteristics and construction

## What the chapter asks for

- A chart is made of boxes. A box is a price interval; a move smaller than one box is
  ignored. An X marks a rise, an O a fall, and a box counts once the price has reached it.
- A column turns when the price goes back by the reversal size, counted in boxes (1, 2, 3,
  5 or any number). A chart is named "box x reversal": `1 x 3`, or `1% x 3` on a log scale.
- No time axis: the x-axis counts changes of direction. Gaps are filled box by box, as if
  the price had traded through them.
- 1-box charts allow one-step-back: a lone mark may turn into the other kind inside the
  same column when the box beside it is free.
- Four ways to feed a bar: close only; high/low (the price in the column's direction first,
  the reversal only if that adds nothing); low/high (the reversal first); and OHLC, four
  prices in an order guessed from where the close sits against the open and the range.
- Intraday interval bars (1 minute, 5 minutes, an hour) give a truer path than one price
  a day and may turn a column during the day.
- A daily chart fed in real time draws the open day in pencil: each new quote undoes the
  day's marks and applies the day's bar as it stands to the chart at the previous close.
  Close only can draw Xs or Os in a day, never both. With high/low the column's direction
  wins: a new X in an X column stays whatever the low does; a reversal drawn by the low
  stays only while the high adds nothing.
- A log scale uses a percentage box: each box is the same percentage step, so the points
  value of a box grows with the price. The old "traditional" step changes of box size are
  rejected in favour of a true log scale.

## How `norsty_pnf` does it

- `construction::Scale` maps prices to integer box levels, fixed (`k * box`) or log
  (`ln(price) / ln(1 + pct)`); `floor` is the highest box a rise has filled, `ceil` the
  lowest box a fall has emptied.
- `construction::Steps` is the rule set as a state machine over prices: waiting for the
  first move of one box, then extending or reversing the last column, with one-step-back
  on 1-box charts. `build` (whole series) and `Live` (bar by bar) feed it the same way.
- `Method` picks the prices of a bar; `ohlc_sequence` is the book's order of the four
  prices, with the column's direction deciding a close exactly mid-range.
- `Live::push` writes a closed bar; `Live::provisional` returns the chart with the open bar
  in pencil and leaves the chart unchanged. The pencil rules of the chapter come out of the
  method rules themselves; no special case is needed.
- Every column keeps the first and last bar that built it, and every box the bar that
  filled it (`Chart::fills`), so a chart never shows what a later bar did.

## Tests

- `tests/vectors.rs`: the shared vectors (the earlier Python and Dart builders give the
  same columns for every method, scale, box and reversal); a property test that columns
  alternate and that a prefix of the prices never sees a column the whole series lacks;
  a property test that `Live` bar by bar, and its pencil chart of each bar, equal `build`.
- `construction::live` unit tests: close only follows the latest price alone and never
  draws both kinds in a day; high/low keeps a new X against a later low; a reversal of the
  low gives way to a new high.

## Left for later chapters

Volatility-based box sizes and showing gaps belong to chapter 6; the choice of method and
time frame to chapters 5 and 6.
