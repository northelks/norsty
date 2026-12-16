# Notes on *The Definitive Guide to Point and Figure*

Notes on Jeremy du Plessis' book (2nd ed.), one file per chapter, in our own words: what
each chapter asks a program to do, how `norsty_pnf` does it and how the tests check it. The
book itself is local only (`_etc/`, never committed); no quotations, tables or charts from
it appear here. Test vectors are synthetic series that reproduce the shape of the book's
worked examples.

| Chapter | Module | Note |
|---|---|---|
| 2 Characteristics and construction | `construction`, `construction::live` | [ch02-construction.md](ch02-construction.md) |
| 3 Patterns and signals | `patterns` | [ch03-patterns.md](ch03-patterns.md) |
| 4 Trend lines | `trendlines` | [ch04-trendlines.md](ch04-trendlines.md) |
| 5 Projecting price targets | `counts` | [ch05-counts.md](ch05-counts.md) |
| 6 Analysing charts: parameters, stops | `params`, `stops` | [ch06-stops-params.md](ch06-stops-params.md) |
| 7 Charts of indicators | `indicators` | [ch07-indicators.md](ch07-indicators.md) |
| 8 Optimisation | `optimise` | [ch08-optimise.md](ch08-optimise.md) |
| 9 Market breadth | `breadth` | [ch09-breadth.md](ch09-breadth.md) |
| 10 Advanced techniques | `overlays` | [ch10-overlays.md](ch10-overlays.md) |
| 11 Chart examples | `reading` | [ch11-reading.md](ch11-reading.md) |
| 12 Bullish and bearish stocks | `scan` | [ch12-scan.md](ch12-scan.md) |

[coverage.md](coverage.md) maps every section of the book to a module and a test, or to
the plan step that fills the gap.

Not a chapter of the book: [adjustments.md](adjustments.md) records how splits and
dividends enter a chart (`adjust`).
