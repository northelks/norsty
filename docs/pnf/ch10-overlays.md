# Chapter 10: advanced techniques

## What the chapter asks for

- Moving averages on P&F run over columns, each column represented by its centre. The
  length depends on the chart's construction (method, reversal, box), so one length does
  not fit all. Averages define the trend; they do not give signals. A crossover of a short
  average over a longer one puts the chart on alert, and the next P&F signal that way, in a
  later column than the crossover, is taken. Short lengths (3 and 5, 5 and 8 columns)
  worked best; longer ones only add delay.
- The parabolic SAR on column highs and lows (acceleration 0.02) is a cleaner trend switch:
  after it switches, take the next signal its way. Taking the switch itself is earlier but
  usually at a worse price; a part of the position may be committed early.
- Bollinger bands on column centres (about 13 columns, two deviations): strong trends hug a
  band; returning inside tells more than leaving; failing to reach a band shows weakness;
  bouncing between bands shows a range. The squeeze is measured in boxes between the bands,
  not in time.
- Activity histograms: marks per box level (where two-way trade happened: support below,
  resistance above, low-activity edges the price passes quickly) and volume per level.
  Freezing a histogram at a date shows how later prices reacted to old activity.

## How `norsty_pnf::overlays` does it

- `centres`, `column_average` (simple or exponential).
- `crossovers(chart, fast, slow, average)` and `parabolic(chart, step, max)` give
  `Switch`es with their bars: a crossover is known when its column is complete, a parabolic
  switch at the box that crossed the stop.
- `filtered(events, switches)`: after each switch, the first basic signal its way at or after
  the switch and before the next.
- `bollinger(chart, n, k)` with the band width in boxes, and `squeezes` (bands as narrow as
  every earlier one).
- `price_activity(chart, upto)` and `volume_at_price(chart, series, volume, upto)`: the two
  histograms as known at a bar.

## Tests

`tests/overlays.rs`: centres and averages over columns, a crossover dated at its column's
completion, a parabolic switch after a top, filtering of signals by the switch, bands and a
squeeze, histograms frozen at a bar, and a property test that switches on a prefix chart
equal the whole chart's switches known by then.

## Left for later

Drawing these on the chart is the Terminal's (P5). Which lengths and factors work on US
stocks is a question for the event study (P4).

## Gaps, the 1-box parabolic, parabolic with lines (B9)

`price_activity_traded` counts only the boxes where the price traded, leaving out boxes a gap
skipped (`params::gaps`), which the chapter finds gives the busy areas sharper edges on small
boxes. `parabolic` takes the acceleration factor (`step`) and works on 1-box charts the same
way; a larger factor switches more often. `switch_stance` reads a switch against the main
45° line: a sell above a bullish support only closes a long, a buy below a bearish resistance
only closes a short.

