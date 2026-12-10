# Chapter 8: optimisation

## What the chapter asks for

- Every chart reader optimises by eye; a program does it over a grid. The inputs are the
  reversal, the box, the construction method, entry and exit signals, signal delay, the
  data, dealing costs and the direction.
- Ground rules to keep the search honest and small: 3-box reversal only (1-box signals are
  not clear-cut), log scale only, a range of percentage boxes, close-only and high/low
  construction. Entries may wait for a rare signal; exits may not, so exits are the first
  opposite double signal or a trailing stop, never triples or catapults.
- Dealing costs stop the search from favouring many tiny trades; the chapter charges 1.5%
  on entry and exit at the middle of the bar.
- Tested grid: 0.5% to 5% by 0.1%, close and high/low, first double-top buy in, first
  double-bottom sell out; later with trailing stops as a second exit.
- Separate, non-overlapping periods give unrelated answers. Re-optimise often over
  overlapping windows that include the latest data, but judge only closed trades, never an
  open position. Close-only construction came out best in the chapter's tests.
- The chapter rejects the in-sample, out-of-sample split for market data; we keep it
  anyway in P4 together with the trial ledger and the deflated Sharpe, since a grid of 92
  points per symbol picks winners by chance as well.

## How `norsty_pnf::optimise` does it

- `Grid::book()` (46 boxes × 2 methods × 3-box), `Dealing::book()` (long, 1.5% each way,
  mid fill); `Fill::NextOpen` for a stricter run.
- `simulate(series, params, dealing)`: builds a log chart, takes the basic signals of
  chapter 3, opens on the first one its way, closes on the first one against it or when the
  P&F trailing stop of chapter 6 is breached, and drops a position still open at the end.
- `optimise` ranks all grid points by compounded profit after costs; `rolling` repeats it
  on overlapping windows, each seeing only its own bars, so the parameters picked at a
  window's last bar use nothing after it.

## Tests

`tests/optimise.rs`: the book grid, long trades from a double top to a double bottom with
returns equal to the closes, costs on both sides, a tight stop closing before the signal, an
open position left out, ranking, and windows whose trades stay inside them.

## Left for later

Universe runs (S&P 100 constituents), the trial ledger and the deflated Sharpe are the
backtest's (P4). Signal delay is not modelled, as in the chapter.
