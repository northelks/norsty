//! `nt_charts`: the chart engine (a port of `norsty_charts`, plan R2), painted straight on
//! the GPU through GPUI's canvas. Point & Figure is built by `norsty_pnf` in the same
//! process. Charts are paint-only: a view hands in a snapshot and gets back the
//! geometry its mouse handlers need (price at y, bar at x, column at x).
//!
//! K13: charts move onto the renderer-neutral core `norsty_charts` (spec → layout → draw
//! ops); [`scene`] paints its ops in GPUI. The small charts (lines, equity) already go
//! through it; the Market's interactive P&F and candles move over step by step.

// The root workspace's lints, relaxed where GPUI's own idioms trip them.
#![expect(
    missing_debug_implementations,
    reason = "GPUI views hold entities, tasks and closures that have no Debug"
)]

pub mod candles;
pub mod levels;
pub mod morph;
pub mod pnf;
pub mod scene;
pub mod small;
pub mod view;

use gpui::{App, Hsla, Window};
use nt_kit::hud::{Label, rect};
use nt_kit::theme::{self as t, MONO};

pub use candles::{CView, CandleGeo, CandleOpts, CandleSnap, candles};
pub use levels::{Level, LevelHit, LevelStyle, LevelTap};
pub use pnf::{PnfGeo, PnfOpts, PnfSnap, pnf};
pub use view::{Ease, Smooth, Viewport};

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

/// Price text with sensible decimals.
pub fn fmt_px(p: f64) -> String {
    if p.abs() >= 1000.0 {
        format!("{p:.1}")
    } else if p.abs() >= 1.0 {
        format!("{p:.2}")
    } else {
        format!("{p:.4}")
    }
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

pub fn range_stats(bars: &[nt_data::Bar], a: usize, b: usize) -> RangeStats {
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
