//! The charts, painted straight on the GPU through GPUI's canvas. They are
//! paint-only: a view hands in a snapshot and gets back the geometry its mouse handlers
//! need (price at y, bar at x).
//!
//! The small charts (lines, equity) go through the renderer-neutral core [`plot`]
//! (spec → layout → draw ops), which [`scene`] paints in GPUI.

pub mod candles;
pub mod equity;
pub mod levels;
pub mod plot;
pub mod scene;
mod spark;
pub mod view;

use crate::draw::{Label, rect};
use crate::theme::{self as t, MONO};
use gpui::{App, Hsla, Window};

pub use candles::{CView, CandleGeo, CandleOpts, CandleSnap, candles};
pub use equity::equity;
pub use levels::{Level, LevelHit, LevelStyle, LevelTap};
pub use spark::spark;
pub use view::{Smooth, Viewport};

/// A horizontal line on a chart: an order, a stop, a target, an agent's level.
#[derive(Debug, Clone)]
pub struct Line {
    pub price: f64,
    pub label: String,
    pub color: Hsla,
    pub dashed: bool,
    /// Where the line starts (epoch seconds); `None` spans the whole chart.
    pub from: Option<i64>,
}

/// A fill (or a strategy's trade) at a bar: a triangle.
#[derive(Debug, Clone)]
pub struct Fill {
    pub t: i64,
    pub price: f64,
    pub buy: bool,
    pub label: String,
}

/// An event on the time axis: news, a report, a split, a dividend.
#[derive(Debug, Clone)]
pub struct EventMark {
    pub t: i64,
    pub kind: EventKind,
    pub label: String,
    pub id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    News,
    Report,
    Split,
    Dividend,
    Signal,
}

impl EventKind {
    pub fn glyph(self) -> &'static str {
        match self {
            EventKind::News => "N",
            EventKind::Report => "R",
            EventKind::Split => "S",
            EventKind::Dividend => "D",
            EventKind::Signal => "◆",
        }
    }
    pub fn color(self) -> Hsla {
        match self {
            EventKind::News => t::text_a(0.7),
            EventKind::Report => t::acc_hi(),
            EventKind::Split => t::agent(),
            EventKind::Dividend => t::c(0.8),
            EventKind::Signal => t::alert(),
        }
    }
}

/// A price tag at the right edge.
pub fn tag(w: &mut Window, cx: &mut App, x: f32, y: f32, text: String, bg: Hsla, fg: Hsla) {
    let l = Label::new(w, text, 10.5, fg, MONO);
    rect(w, x, y - 8.0, l.width() + 8.0, 16.0, bg);
    l.paint(w, cx, x + 4.0, y - 6.5);
}

/// A step for grid lines: 1, 2, 2.5 or 5 times a power of ten, about 44 px apart.
pub fn nice_step(range: f64, px_h: f32) -> f64 {
    let raw = range / f64::from((px_h / 44.0).max(1.0));
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let mag = 10f64.powf(raw.log10().floor());
    for m in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if m * mag >= raw {
            return m * mag;
        }
    }
    10.0 * mag
}

/// The statistics of a selected range of bars (plan B.4).
#[derive(Debug, Clone, Default)]
pub struct RangeStats {
    pub bars: usize,
    pub from: i64,
    pub to: i64,
    pub change: f64,
    pub high: f64,
    pub low: f64,
    pub volume: f64,
    pub max_dd: f64,
    pub up_bars: usize,
}

pub fn range_stats(bars: &[crate::Bar], a: usize, b: usize) -> RangeStats {
    let (a, b) = (a.min(b), a.max(b).min(bars.len().saturating_sub(1)));
    if bars.is_empty() || a > b {
        return RangeStats::default();
    }
    let w = &bars[a..=b];
    let mut peak = w[0].c;
    let mut dd: f64 = 0.0;
    for x in w {
        peak = peak.max(x.c);
        dd = dd.min(x.c / peak - 1.0);
    }
    RangeStats {
        bars: w.len(),
        from: w[0].t,
        to: w[w.len() - 1].t,
        change: w[w.len() - 1].c / w[0].o - 1.0,
        high: w.iter().map(|x| x.h).fold(f64::MIN, f64::max),
        low: w.iter().map(|x| x.l).fold(f64::MAX, f64::min),
        volume: w.iter().map(|x| x.v).sum(),
        max_dd: dd,
        up_bars: w.iter().filter(|x| x.c >= x.o).count(),
    }
}
