//! Point & Figure charts after Jeremy du Plessis, *The Definitive Guide to Point and Figure*
//! (2nd ed.), one module per chapter; the notes in our own words are in `docs/pnf/`.
//!
//! - [`construction`] (ch. 2): boxes are integer levels. With a fixed box the level `k` is
//!   the price `k * box`; with a percentage box it is `(1 + pct) ** k`. An X box is plotted
//!   once price has reached the level ("the glass is full"), an O box once price has fallen
//!   to it ("the glass is empty"). A 1-box reversal chart may hold an X and an O in one
//!   column (one-step-back). [`construction::live`] keeps a chart bar by bar, with the open
//!   bar drawn in pencil.
//! - [`adjust`]: split-adjusted prices as known at a bar, and the ranges between splits.
//! - [`breadth`] (ch. 9): Bullish Percent, Bullish Trend Percent and X-Column Percent over an
//!   index with changing members; zones and crossings of 30, 50, 70.
//! - [`sequence`]: the chart as a token string (`X7> O3< X5=`), decodable back
//!   into its columns; letters for searches and next-column odds.
//! - [`flip`] (ch. 6): a chart flipped upside down and the mirror of every fact, the
//!   metamorphic test that no rule favours one side.
//! - [`counts`] (ch. 5): vertical, horizontal and 1-box counts with their establishment,
//!   activation, achievement and negation; risk:reward, clusters, Fibonacci retracements.
//! - [`patterns`] (ch. 3): double, triple and multiple tops and bottoms, triangles,
//!   catapults, traps and broadening, patterns reversed, poles, 1-box semi-catapults.
//! - [`trendlines`] (ch. 4): main 45° lines that alternate, internal lines, parallels,
//!   touches, breaks and their confirmation, signals read against the line, shakeouts.
//! - [`indicators`] (ch. 7): normalised relative strength, OBV, momentum and P&F charts of
//!   any indicator line on the price series' bars.
//! - [`overlays`] (ch. 10): column averages, Bollinger bands and squeezes, the parabolic on
//!   columns as a trend switch for P&F signals, price and volume activity histograms.
//! - [`stops`], [`params`] (ch. 6): signal, trailing (percent, ATR, centre breach) and
//!   column-change stops, low-risk entries; box sizes by price share or volatility, gaps.
//! - [`reading`] (ch. 11): one snapshot of a chart in the book's order of reading: lines,
//!   counts, signals, the current column.
//! - [`scan`] (ch. 12): buy, sell and watch lists from fresh signals, the trend, a shorter
//!   horizon and relative strength.
//! - [`ta`]: the indicators the chapters on overlays and box sizes need.
//!
//! Every column carries the first and last bar that built it, and every box the bar that
//! filled it: nothing on a chart depends on a later bar.

pub mod adjust;
pub mod breadth;
pub mod construction;
pub mod counts;
pub mod facts;
pub mod flip;
pub mod horizons;
pub mod indicators;
pub mod overlays;
pub mod params;
pub mod patterns;
pub mod reading;
pub mod scan;
pub mod sequence;
pub mod stops;
pub mod ta;
pub mod trendlines;

pub use construction::live::Live;
pub use construction::{Bar, Chart, Column, Kind, Method, Scale, ScaleKind, Series, build};
