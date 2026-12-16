# Chapter 5: price targets

## What the chapter asks for

- Counts project a thrust (vertical) or a congestion (horizontal) by the reversal. They
  give no time, only a price; nearer targets must be met before further ones matter.
- 1-box charts: horizontal counts only. Measure the width of the congestion, most often
  across the row with the most boxes (blank squares included), and project it by the width
  in boxes up and down from that row; once the breakout comes, only its direction stays.
  Other ways to measure the width (average row, between walls, at the breakout row) land
  within a box or two.
- 3-box charts: one direction per pattern, set by the breakout.
  - Vertical: the length of a completed column times the reversal, from the far end of the
    column before it (not from the low of the whole pattern). Only some columns count:
    the first move off a bottom or top, off a mini-bottom or mini-top (a reversal with a
    tail past the previous one), the second move when the first is short and the second
    base sits at or one box past the first, and columns that reshape the chart,
    such as breakouts from congestion.
  - Horizontal: a pattern with a wall in, congestion and a column out the other way; the
    columns across, walls included, times the reversal, from the pattern's low (high).
    Wider patterns behind the same exit give further counts.
- Stages: established when the column length or the width is fixed, activated once the
  price goes past the counted column or the pattern, negated once it goes past the anchor
  the other way. Counts with the trend are expected to be met; a count against the trend
  met, or one with the trend negated or never activated, warns that the trend is tiring.
- Clusters of targets make an area likelier. Downside targets at or below zero mean the
  column or box size is wrong; log scale gives believable ones.
- Log scale: extension = boxes × reversal × ln(1 + box), applied to the log of the anchor.
- 5-box vertical counts are rarely useful; 2-box counts are shorter.
- Risk:reward is reward over risk: reward from the entry (the activation point) to the
  target, risk from the entry to the stop, with two stops: where the first opposite signal
  would come, and past the anchor. Around three is good; very high ratios are suspect.
- Fibonacci retracements (38.2%, 50%, 61.8%) often agree with counts.

## How `norsty_pnf::counts` does it

- Projection is level arithmetic: `target = anchor ± boxes × reversal` levels. On a fixed
  scale that is the book's price rule, on a percentage scale its log rule, with no extra
  code.
- `vertical(chart, events)`: a column becomes a count when the next column starts (its
  bar is `established`). First moves are columns whose preceding base went past the base
  before it (bottoms, tops, mini-bottoms and mini-tops all have this shape); second moves
  follow a short first move with a base at or one box past; breakout columns are those with
  a triple or wider breakout of chapter 3.
- `horizontal(chart)`: for every exit column, every wall to its left that covers the
  breakout row with nothing between reaching it; the count is established and activated at
  the bar that fills the breakout box.
- `one_box(chart, events)`: for every semi-catapult of chapter 3, the busiest row of the
  congestion it breaks (ties go to the middle, then lower), its width from the first to the
  last column touching it, toward the breakout; negated past the pattern.
- `Count` keeps the bars of activation, achievement and negation, two stop levels and
  `reward_to_risk`, `impossible` and `open_at`. `clusters` groups open targets within a
  percentage; `retracements` gives the three Fibonacci levels.

## Tests

`tests/counts.rs`: a vertical count off a bottom through establishment, activation and
achievement, with both reward:risk ratios; a negated count; the downside mirror; a second
move after a short first; a horizontal count across a base; a 1-box row count; the log rule
on a 1% chart; an impossible count; clusters and retracements; and a property test that a
count established before bar `n` is the same, stage by stage, on the chart of the first `n`
bars. The property test caught a level passed before a column started being dated at the
column's end.

## Left for later

The other 1-box width methods, the De Villiers and Taylor 3-box row count, and judging
trend strength from counts met or negated are for the event study (P4).

## Reading counts (B4)

- `one_box_by(chart, events, rule)`: the chapter's four rows for a 1-box count: the busiest
  (the default), the middle of the pattern, the row the breakout crosses, the row where the
  breakout column starts; their targets come out close, as the chapter finds.
- `de_villiers_taylor(chart, events)`: on charts of a reversal of two or more, the busiest row
  across the congestion a basic breakout left, its width times the reversal. Kept out of
  `find`, as the chapter keeps it out of use.
- `opposing_at`: the counts open on each side at a bar. `trend_counts`: for a trend, counts
  its way achieved and counts against it negated (reinforcing), counts against it achieved
  and counts its way negated or cancelled before activation (weakening). `unfulfilled_at`:
  counts of a side not achieved by a bar. `record_at`: met, negated and open by a bar, the
  instrument's record as a counter. All read stages known by the bar only.
- `reward_to_risk` is symmetric, so a short reads as the mirrored long.

