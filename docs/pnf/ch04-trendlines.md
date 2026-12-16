# Chapter 4: trend lines

## What the chapter asks for

- Subjective lines work on any chart; on 3-box charts the square grid also allows
  objective 45° lines, one box per column, needing a single anchor point.
- Why 45°: on a reversal of `r` boxes each thrust needs the reversal plus two boxes
  to keep the pace (five up, three down on a 3-box chart). A break means the
  trend no longer gains a box per reversal; on wider reversals a break weighs more.
- A bullish support line starts below the low of an O column, a bearish resistance line
  above the high of an X column. They alternate: once the support breaks, the resistance
  is drawn from the highest top that gives a line nothing has broken, and back again.
- A break counts when a signal comes with it: at the break, just before it, or the next
  signal after it; without one, look for a wider pattern, else use a depth rule (around
  four boxes).
- 1-box and high/low charts break 45° lines often; close-only 3-box charts are steadier.
  Log scale lines are drawn the same way on the log grid.
- Internal lines start from reaction lows of an uptrend (highs of a downtrend) and show
  support closer to the price; touches and clusters make a line stronger.
- Parallels drawn across from the price mark the channel; a common rule starts them
  at the top after the longest reaction, with judgement when that cuts the price. A breach
  means the move is accelerating, often overbought or oversold.
- Signal rules: a buy above a bullish support line may open a long; a sell above it only
  closes or reduces one. A sell below a bearish resistance line may open a short; a buy
  below it only closes one.

## How `norsty_pnf::trendlines` does it

- `Line` holds the trend, its anchor column and box, the bar it was drawn at, its `Break`
  (column, box, bar, depth) and its touches (reactions that came back to the box next to
  the line). `Line::at(column)` gives the box the line passes through.
- `main_lines(chart, events)` starts at the first basic signal: a bull line from the lowest
  bottom before it that nothing broke (or the low of an opening X column), then follows it to
  its break and draws the opposite line from the best extreme between the anchor and the
  break, drawn at the break's bar.
- `internal_lines` adds one line from each reaction inside each main line's life, drawn
  when the next column starts.
- `parallel(chart, line, upto)` takes the column after the longest reaction left of `upto`;
  calling it with an earlier `upto` looks further left, as the chapter suggests.
- `stance(event, mains)` reads a signal against the main line standing at its bar;
  `confirmation(line, events, near)` classifies a break as confirmed at the break, after it,
  or not at all; `shakeouts` finds the first opposite signal of a trend that leaves the line
  standing.

## Tests

`tests/trendlines.rs`: a 5-up-3-down rise with three touches and a break, the bearish line
that follows, signal stances, internal lines, a shakeout, a parallel, and a property test
that a line drawn before bar `n` is the same, with the same break, on the chart of the first
`n` bars.

## Left for later

Subjective lines belong to the Terminal (drawn by hand). Clusters of internals as a strength
score, and the depth rule for unconfirmed breaks, wait for the event study (P4).

## Strength (B3)

`strength(chart, line, others, bar)`: a line's strength as known at a bar: reactions of its
anchor kind, complete by then and before the line broke, that came back to the box next to
it (touches) or stopped one box short (near touches), and the other lines standing within
two boxes of it in the current column (a cluster). `strongest_at` ranks the lines standing
at a bar by a touch counting twice a near touch or a neighbour, so an internal line touched
often can outrank an untouched main line, as the chapter says it may; the main line wins a
tie. A property test holds the strength at a bar equal on the whole chart and on its prefix.

