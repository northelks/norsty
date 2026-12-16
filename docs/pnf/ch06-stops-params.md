# Chapter 6: analysing charts, parameters and stops

## What the chapter asks for

- Know the time horizon first. The reversal changes the method of analysis (1-box looks
  inside 3-box; 2-box sits between) but not the horizon; the box size and the data's time
  frame change the horizon. Keep a universe consistent with one percentage box on log
  charts. Work with two or three charts per instrument: one to trade, others to inform.
- Box size: about a percentage of the price rounded to a sensible step, or from volatility
  (a multiple of the average true range over a period that matches the horizon). Volatility
  moves, so a box from today's volatility may not suit old data; log charts avoid that.
- Gaps (boxes no trading passed through) show ease of movement and volatility; many of them
  mean the box is too small for the data. A column of `n` boxes without gaps took at least
  `n` periods.
- The worked analyses read a chart in order: trend lines first, then counts, signals,
  looking left for support, with not every signal taken.
- Stops: the initial stop sits where the signal stops being true (the first opposite
  double signal on 3-box, or a row or two further after looking left, or past the pattern;
  on 1-box a box past a shallow pattern or past the pivot row of a deep one). Splitting the
  exit between two levels is fine. A protective stop trails the highest X (lowest O) by a
  percentage (best on log charts) or by a multiple of ATR recomputed every column. Avoid
  whipsaws by waiting for the next signal, a bigger pattern, or the centre of a column past
  the stop. A column-change stop uses a second chart whose reversal equals the stop.
- Low-risk entries: on the far side of the pattern, in the trend's direction, with the
  stop a box past the pattern; the break itself is the higher-risk entry.

## How `norsty_pnf` does it

- `params::pct_box`, `params::volatility_box` (ATR from bars up to a given bar only),
  `params::gaps` (per column: boxes no bar of the column traded inside, and the least number
  of bars that built it).
- `stops::signal_stop`: a box past the latest column of the other kind.
- `stops::trailing`: percent or distance (the caller gives the distance at a bar, for an
  ATR stop a multiple of the ATR then), stepped box by box with new extremes, breached by any
  box or by the column's centre, each step and the breach with its bar.
- `stops::column_change_reversal`: the reversal of a log chart whose column change is the
  stop (boxes compound).
- `stops::low_risk_entries`: a column of the trend's kind starting off a base that held at
  or beyond the previous one, inside a standing main 45° line; entry at the reversal box,
  stop a box past the lower base.

## Tests

`tests/stops.rs`: signal stops, a percent stop that steps and breaks, the centre rule
waiting for half a column, a distance stop with values per bar, the short mirror, the
column-change reversal, a low-risk entry, box sizes, gaps, and a property test that a
trailing stop on a prefix chart is the same as the whole chart's up to that bar. That test
caught steps dated at the end of a column instead of at each box.

## Left for later

Several time frames side by side are the Terminal's (P5). Choosing among stops by results
is the backtest's (P4).

## Flipping a chart (plan B1)

The chapter suggests turning a chart upside down when in doubt: a reader who leans one way
reads the flipped chart with the other lean, and a chart that looks like a strong recovery
upside down is a strong decline the right way up. In a program the flip is a test rather
than a habit. `flip` mirrors prices around a pivot level (a fixed box subtracts the price
from the pivot's price, a percentage box divides the pivot's price by it) and swaps highs
and lows; `flip::Mirror` gives the mirror of every fact: X and O, buy and sell, bull and
bear lines, upside and downside triangles, levels `l → pivot - l`, bars unchanged.

`tests/flip.rs` checks, on random bars of every method, scale and reversal, that the chart
of the flipped bars is the mirror of the chart, and that patterns, main and internal
lines, stances, counts, low-risk entries, signal stops and the chapter-11 reading are all
mirrors too; on a fixed scale also the parabolic and the column-average crossovers. Bars
are generated off the box boundaries so rounding cannot tip a price either way.

The test found four rules that leaned to one side, each fixed with a regression test:
a first bar that moved a box both ways always opened an X column (now the larger move
wins, a tie waits); a 1-box count's tie between rows took the lower row for buys and sells
alike (now the row nearer the pattern's far end); semi-catapults of one bar were ordered by
level upward, wrong for sells (now in the order the column filled); equal column averages
counted as the fast one below (now a tie is no cross).

The same test for the LLM reader: `BlindChart::flipped` turns a blind chart over, and
`norsty lfn flip read_chart` asks `read_chart` about each chart of
`read_chart::flip_charts` and its flip; a reader without a bias gives mirrored directions.
The report counts mirrored pairs and the pairs read up both ways or down both ways. It
spends the subscription, so it is run by the user.

## Several charts of one instrument (B5)

`horizons::Horizon` is one chart of the instrument (its drawing, its fact log and the times
of its bars, daily or intraday); a set of them is read at one moment, each knowing only the
bars closed by then. `trends_at` gives the main line standing on each (a shorter-term chart
turns before the longer one, as the chapter's FTSE example shows); `shared_targets` groups
the open targets of two or more charts that home in on one price, the weight the chapter
gives counts that agree across horizons.

