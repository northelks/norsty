# Chapter 12: dividing stocks into bullish and bearish

## What the chapter asks for

- Every 3-box chart is bullish (last signal a buy) or bearish (last signal a sell), so a
  universe divides at once; log charts with one percentage box keep the sensitivity equal.
  This is the Bullish Percent condition, too broad to pick from.
- Narrow it: the signal is fresh (one or two boxes past the breakout), the 45° trend agrees,
  and a shorter horizon (half the box) confirms with a column past the previous one of its
  kind. That yields four lists: buy today, buy watchlist (short chart still correcting),
  sell today, sell watchlist.
- Relative strength drawn with the same box: its last signal (however old) agreeing with
  the price chart makes a stock stronger.
- Targets and risk:reward can narrow further (for example a ratio above 2).

## How `norsty_pnf::scan` does it

`classify(medium, short, relative_strength, rules)` takes chapter-11 readings of the
medium chart, the half-box chart and optionally the relative-strength chart, and gives a
`Verdict`: the list (`Buy`, `BuyWatch`, `Sell`, `SellWatch`, `Neither`), the medium chart's
side, the relative-strength side, and the best reward:risk of an active count the signal's
way. `ScanRules` holds the freshness in boxes and whether the trend must agree.

## Tests

`tests/scan.rs`: a fresh buy with the trend confirmed by the half-box chart, the watchlist
when the short chart corrects, an old signal left out, and the relative-strength side.

## Left for later

Running the scan over the universe every day and the scanner panel are P4 and P5; alerts
stay an idea (plan §4).
