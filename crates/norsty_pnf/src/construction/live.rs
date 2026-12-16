//! A chart kept bar by bar while data arrives (book ch. 2, real-time end-of-interval
//! charts).
//!
//! A daily chart takes one bar a day. While the day is still open, its boxes are written
//! "in pencil": every new quote throws away what the day drew so far and applies the day's
//! bar as it stands now to the chart as it was at the previous close. The two methods differ
//! only through their rules, not through any extra code here:
//!
//! - close only: the latest price alone decides, so the day can draw Xs or Os but never
//!   both, and a breakout of the morning may be gone by the afternoon;
//! - high/low: the price in the column's direction is tested first, so once the day's high
//!   has added an X to an X column, no later low can take it away; a reversal drawn by the
//!   low stays only while the high adds nothing.
//!
//! [`Live::push`] writes a closed bar in ink; [`Live::provisional`] shows the pencil marks of
//! the open bar without changing the chart. Bars are numbered in the order they were pushed,
//! the same numbers [`super::build`] gives to series positions.

use super::{Bar, BuildError, Chart, Method, Scale, ScaleKind, Steps};

/// A P&F chart that grows by one closed bar at a time.
#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    steps: Steps,
    bars: usize,
    /// The chart of the closed bars, kept up to date by each push.
    chart: Chart,
}

impl Live {
    pub fn new(
        box_size: f64,
        reversal: i64,
        method: Method,
        scale: ScaleKind,
    ) -> Result<Self, BuildError> {
        let steps = Steps::new(Scale::new(scale, box_size)?, reversal, method)?;
        let chart = steps.chart();
        Ok(Self { steps, bars: 0, chart })
    }

    /// Writes a closed bar; it never changes after this.
    pub fn push(&mut self, bar: Bar) {
        self.steps.bar(self.bars, bar);
        self.bars += 1;
        self.steps.refresh(&mut self.chart);
    }

    /// The chart as it would stand if the open bar closed with these prices now; the chart
    /// itself does not change.
    #[must_use]
    pub fn provisional(&self, open_bar: Bar) -> Chart {
        let mut pencil = self.steps.clone();
        pencil.bar(self.bars, open_bar);
        pencil.chart()
    }

    /// The chart of the closed bars.
    #[must_use]
    pub fn chart(&self) -> Chart {
        self.chart.clone()
    }

    /// The chart of the closed bars, without a copy.
    #[must_use]
    pub const fn chart_ref(&self) -> &Chart {
        &self.chart
    }

    /// How many closed bars the chart holds.
    pub const fn bars(&self) -> usize {
        self.bars
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::Kind;

    fn close(c: f64) -> Bar {
        Bar { open: c, high: c, low: c, close: c }
    }

    fn hl(high: f64, low: f64) -> Bar {
        Bar { open: high, high, low, close: low }
    }

    fn kinds(chart: &Chart) -> Vec<(Kind, i64, i64)> {
        chart.columns.iter().map(|c| (c.kind, c.lo, c.hi)).collect()
    }

    /// A 1 x 3 close-only chart ending in an X column from 10 up to 15.
    fn rising_close_chart() -> Live {
        let mut live = Live::new(1.0, 3, Method::Close, ScaleKind::Fixed).unwrap();
        for c in [10.0, 11.0, 12.0, 13.0, 14.0, 15.0] {
            live.push(close(c));
        }
        live
    }

    #[test]
    fn close_only_pencil_follows_the_latest_price_alone() {
        let live = rising_close_chart();
        let ink = live.chart();
        // A fall of three boxes during the day would reverse...
        let down = live.provisional(close(12.0));
        assert_eq!(down.columns.len(), ink.columns.len() + 1);
        assert_eq!(down.columns.last().unwrap().kind, Kind::O);
        // ...but a later quote back up replaces it: one day draws Xs or Os, never both.
        let up = live.provisional(close(16.0));
        assert_eq!(up.columns.len(), ink.columns.len());
        assert_eq!(up.columns.last().unwrap().hi, 16);
        // The ink is untouched by either.
        assert_eq!(live.chart(), ink);
    }

    #[test]
    fn high_low_keeps_a_new_x_against_a_later_low() {
        let mut live = Live::new(1.0, 3, Method::HighLow, ScaleKind::Fixed).unwrap();
        for (h, l) in [(10.0, 10.0), (11.0, 10.5), (13.0, 12.0), (15.0, 14.0)] {
            live.push(hl(h, l));
        }
        // The day's high adds an X; its low would be a three-box reversal on its own.
        let pencil = live.provisional(hl(16.0, 12.0));
        assert_eq!(kinds(&pencil).last(), Some(&(Kind::X, 10, 16)));
    }

    #[test]
    fn high_low_reversal_of_the_low_gives_way_to_a_new_high() {
        let mut live = Live::new(1.0, 3, Method::HighLow, ScaleKind::Fixed).unwrap();
        for (h, l) in [(10.0, 10.0), (11.0, 10.5), (13.0, 12.0), (15.0, 14.0)] {
            live.push(hl(h, l));
        }
        // Morning: only the low has moved, three boxes down: a column of Os in pencil.
        let morning = live.provisional(hl(15.0, 12.0));
        assert_eq!(morning.columns.last().unwrap().kind, Kind::O);
        // Afternoon: a new high adds an X, and the Os are rubbed out.
        let afternoon = live.provisional(hl(16.0, 12.0));
        assert_eq!(kinds(&afternoon).last(), Some(&(Kind::X, 10, 16)));
        assert_eq!(afternoon.columns.len(), live.chart().columns.len());
    }

    /// The chart kept by each push equals the chart built anew from the steps.
    #[test]
    fn the_kept_chart_is_the_built_one() {
        for (reversal, method) in [(3, Method::Close), (1, Method::HighLow), (2, Method::Ohlc)] {
            let mut live = Live::new(1.0, reversal, method, ScaleKind::Fixed).unwrap();
            let mut price = 50.0f64;
            for i in 0..400u32 {
                price =
                    (price + 3.0 * (f64::from(i) * 0.37).sin() + 0.8 * (f64::from(i) * 2.1).cos())
                        .max(1.0);
                live.push(Bar { open: price, high: price + 1.2, low: price - 1.3, close: price });
                assert_eq!(live.chart_ref(), &live.steps.chart(), "bar {i}");
            }
        }
    }

    #[test]
    fn provisional_equals_the_push_of_the_same_bar() {
        let mut live = rising_close_chart();
        let pencil = live.provisional(close(11.0));
        live.push(close(11.0));
        assert_eq!(live.chart(), pencil);
        assert_eq!(live.bars(), 7);
    }
}
