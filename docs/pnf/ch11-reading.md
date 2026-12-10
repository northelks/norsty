# Chapter 11: chart examples

## What the chapter asks for

The chapter is a set of worked charts of indices, shares, currencies and commodities on
several box sizes and construction methods. Each is read in the same order:

1. draw the 45° lines that carve the chart into bull and bear sections, main first, then
   internal lines from reactions, noting touches that strengthen them;
2. place the counts and note which were met, exceeded (bull or bear market action),
   cancelled, or are still open, and where they cluster;
3. read the signals and patterns (fulcrums, catapults, poles, traps) against that trend;
4. look at other box sizes or a 1-box chart for detail where the 3-box chart is coarse.

## How `norsty_pnf::reading` does it

`read(chart, rules)` returns a `Reading` at the chart's last bar: the standing main line
and internal lines, the last basic signal and its stance against the line, all chapter-3
events, the counts open, met and cancelled, the current column (kind, edge, whether it went
past the previous column of its kind) and the scale. It is the one view the Terminal, the
MCP server and strategies share. It reads the chart as built, so the chart must be built from
the bars known at the moment of reading.

## The acceptance run

The plan's chapter-11 acceptance check (plan P6) runs `read` over the user's downloaded
data for the US instruments the book draws, on the book's box sizes and methods, and
compares the lines, counts and signals with the chapter by eye. The repository holds no
market data, so the run is local and its notes stay out of git when they would quote the
book's charts.

## Tests

`tests/scan.rs` covers a reading of a synthetic 45° rise with a fresh buy.
