//! Flipping a chart upside down (book ch. 6): the same price history mirrored, so that a
//! rise becomes a fall of the same number of boxes. The book flips charts to take the
//! analyst's bias out; here the flip is first a metamorphic test: every fact of the
//! flipped chart must be the mirror of the original's (a double top becomes a double
//! bottom, support becomes resistance), or a rule treats the two sides differently.
//!
//! Levels mirror around a pivot level `m`: level `l` becomes `m - l`. On a fixed scale the
//! price `p` becomes `m * box - p`; on a percentage scale it becomes `price(m) / p`. Highs
//! and lows swap. Bars keep their index, so every fact keeps its `known_at`.

use crate::construction::{Chart, Column, Kind, Scale, ScaleKind};
use crate::counts::{Count, Measure};
use crate::overlays::Switch;
use crate::patterns::{Event, Pattern, Side, Triangle};
use crate::stops::LowRisk;
use crate::trendlines::{Break, Line, Stance, Trend};

/// The mirror of a price around level `pivot` of `scale`.
#[must_use]
pub fn price(scale: &Scale, pivot: i64, p: f64) -> f64 {
    match scale.kind {
        ScaleKind::Fixed => scale.price(pivot) - p,
        ScaleKind::Pct => scale.price(pivot) / p,
    }
}

/// A price series mirrored around `pivot`; highs and lows trade places, so pass the lows
/// as `high` and the highs as `low` of the flipped series (see [`Flipped`]).
#[must_use]
pub fn prices(scale: &Scale, pivot: i64, series: &[f64]) -> Vec<f64> {
    series.iter().map(|&p| price(scale, pivot, p)).collect()
}

/// A whole bar series flipped: `high` is the mirror of the lows, `low` of the highs.
#[derive(Debug, Clone, PartialEq)]
pub struct Flipped {
    pub open: Vec<f64>,
    pub high: Vec<f64>,
    pub low: Vec<f64>,
    pub close: Vec<f64>,
}

/// Flips open, high, low and close around `pivot`.
#[must_use]
pub fn bars(
    scale: &Scale,
    pivot: i64,
    open: &[f64],
    high: &[f64],
    low: &[f64],
    close: &[f64],
) -> Flipped {
    Flipped {
        open: prices(scale, pivot, open),
        high: prices(scale, pivot, low),
        low: prices(scale, pivot, high),
        close: prices(scale, pivot, close),
    }
}

/// A fact that has a mirror image around a pivot level.
pub trait Mirror {
    #[must_use]
    fn mirror(&self, pivot: i64) -> Self;
}

impl Mirror for Kind {
    fn mirror(&self, _pivot: i64) -> Self {
        match self {
            Self::X => Self::O,
            Self::O => Self::X,
        }
    }
}

impl Mirror for Side {
    fn mirror(&self, _pivot: i64) -> Self {
        self.opposite()
    }
}

impl Mirror for Trend {
    fn mirror(&self, _pivot: i64) -> Self {
        match self {
            Self::Bull => Self::Bear,
            Self::Bear => Self::Bull,
        }
    }
}

impl Mirror for Stance {
    fn mirror(&self, _pivot: i64) -> Self {
        match self {
            Self::OpenLong => Self::OpenShort,
            Self::OpenShort => Self::OpenLong,
            Self::CloseLong => Self::CloseShort,
            Self::CloseShort => Self::CloseLong,
        }
    }
}

impl Mirror for Triangle {
    fn mirror(&self, _pivot: i64) -> Self {
        match self {
            // Rising bottoms flipped are falling tops.
            Self::Upside => Self::Downside,
            Self::Downside => Self::Upside,
            Self::Symmetrical => Self::Symmetrical,
        }
    }
}

impl Mirror for Pattern {
    fn mirror(&self, _pivot: i64) -> Self {
        *self
    }
}

impl Mirror for Column {
    fn mirror(&self, pivot: i64) -> Self {
        let Self { kind, lo, hi, i0, i1, osb } = *self;
        Self { kind: kind.mirror(pivot), lo: pivot - hi, hi: pivot - lo, i0, i1, osb }
    }
}

impl Mirror for Chart {
    fn mirror(&self, pivot: i64) -> Self {
        let Self { scale, reversal, method, columns, fills } = self;
        Self {
            scale: *scale,
            reversal: *reversal,
            method: *method,
            columns: columns.iter().map(|c| c.mirror(pivot)).collect(),
            // Fills run from the column's lowest box up; flipped, the order turns over.
            fills: fills.iter().map(|f| f.iter().rev().copied().collect()).collect(),
        }
    }
}

impl Mirror for Event {
    fn mirror(&self, pivot: i64) -> Self {
        let Self { pattern, side, column, level, bar, context, triangle, resistance_left } = *self;
        Self {
            pattern: pattern.mirror(pivot),
            side: side.mirror(pivot),
            column,
            level: pivot - level,
            bar,
            context,
            triangle: triangle.map(|t| t.mirror(pivot)),
            resistance_left,
        }
    }
}

impl Mirror for Break {
    fn mirror(&self, pivot: i64) -> Self {
        let Self { column, level, bar, depth } = *self;
        Self { column, level: pivot - level, bar, depth }
    }
}

impl Mirror for Line {
    fn mirror(&self, pivot: i64) -> Self {
        let Self { trend, column, level, drawn, broken, touches } = *self;
        Self {
            trend: trend.mirror(pivot),
            column,
            level: pivot - level,
            drawn,
            broken: broken.map(|b| b.mirror(pivot)),
            touches,
        }
    }
}

impl Mirror for Measure {
    fn mirror(&self, pivot: i64) -> Self {
        match *self {
            Self::Vertical { basis } => Self::Vertical { basis },
            Self::Horizontal { entry } => Self::Horizontal { entry },
            Self::Row { row } => Self::Row { row: pivot - row },
            Self::RowTimesReversal { row } => Self::RowTimesReversal { row: pivot - row },
        }
    }
}

impl Mirror for Count {
    fn mirror(&self, pivot: i64) -> Self {
        let Self {
            measure,
            side,
            column,
            boxes,
            anchor,
            target,
            entry,
            stops,
            established,
            activated,
            achieved,
            negated,
        } = *self;
        Self {
            measure: measure.mirror(pivot),
            side: side.mirror(pivot),
            column,
            boxes,
            anchor: pivot - anchor,
            target: pivot - target,
            entry: pivot - entry,
            stops: stops.map(|s| pivot - s),
            established,
            activated,
            achieved,
            negated,
        }
    }
}

impl Mirror for LowRisk {
    fn mirror(&self, pivot: i64) -> Self {
        let Self { side, column, entry, stop, bar } = *self;
        Self { side: side.mirror(pivot), column, entry: pivot - entry, stop: pivot - stop, bar }
    }
}

impl Mirror for Switch {
    fn mirror(&self, pivot: i64) -> Self {
        let Self { side, column, bar } = *self;
        Self { side: side.mirror(pivot), column, bar }
    }
}

impl<T: Mirror> Mirror for Option<T> {
    fn mirror(&self, pivot: i64) -> Self {
        self.as_ref().map(|x| x.mirror(pivot))
    }
}

impl<T: Mirror> Mirror for Vec<T> {
    fn mirror(&self, pivot: i64) -> Self {
        self.iter().map(|x| x.mirror(pivot)).collect()
    }
}

impl Mirror for crate::reading::Current {
    fn mirror(&self, pivot: i64) -> Self {
        let Self { index, kind, edge, beyond_previous } = *self;
        Self { index, kind: kind.mirror(pivot), edge: pivot - edge, beyond_previous }
    }
}

impl Mirror for crate::reading::Reading {
    fn mirror(&self, pivot: i64) -> Self {
        let Self {
            bar,
            trend,
            internals,
            last_signal,
            stance,
            events,
            open_counts,
            achieved,
            negated,
            column,
            scale,
        } = self;
        Self {
            bar: *bar,
            trend: trend.mirror(pivot),
            internals: internals.mirror(pivot),
            last_signal: last_signal.mirror(pivot),
            stance: stance.mirror(pivot),
            events: events.mirror(pivot),
            open_counts: open_counts.mirror(pivot),
            achieved: achieved.mirror(pivot),
            negated: negated.mirror(pivot),
            column: column.mirror(pivot),
            scale: *scale,
        }
    }
}
