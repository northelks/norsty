//! Point & Figure (a port of `pnf_chart.dart`): built by `norsty_pnf` from many years of
//! bars, any box (percent or points, or picked from ATR) and reversal, the four methods,
//! columns shifted back in time, the analysis (double and triple tops and bottoms, the
//! 45-degree lines, the vertical count), a picked column with its bars, a range of
//! columns highlighted from the candles, and the shared crosshair price.

use std::cell::{Cell, RefCell};

use crate::levels::{self, Level, LevelHit, Plot};
use std::rc::Rc;

use gpui::{App, Bounds, ContentMask, Pixels, Window, prelude::*, px, size};
use norsty_pnf::counts::{self, Count};
use norsty_pnf::patterns::{self, Event, Pattern, Rules, Side};
use norsty_pnf::trendlines::{self, Line, Trend};
use norsty_pnf::{Chart, Kind, Method, ScaleKind, Series, ta};
use nt_data::Bar;
use nt_kit::hud::{Label, arc_pts, dashed, hline, origin, paint, poly, rect, vline};
use nt_kit::theme::{self as t, MONO};

use crate::{fmt_px, tag};

#[derive(Debug, Clone, PartialEq)]
pub struct PnfOpts {
    /// Box: percent when `scale` is Pct, price points when Fixed.
    pub box_size: f64,
    pub auto_box: bool,
    pub reversal: i64,
    pub method: Method,
    pub scale: ScaleKind,
    /// Columns hidden on the right (moved back in time).
    pub shift: usize,
    pub analysis: bool,
    pub max_cell: f32,
    pub axis: bool,
    /// Cell size against the fitted one: 1 fits the columns to the height, > 1 zooms in.
    pub zoom: f32,
    /// Vertical offset of the view in boxes (positive shows higher prices).
    pub voff: f32,
    /// The eased view of an interactive chart: columns across and the middle level.
    pub view: Option<PView>,
}

/// The view a P&F chart is drawn with: the first column at the left edge, the columns
/// across, the box level in the middle of the plot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PView {
    pub start: f64,
    pub span: f64,
    pub yc: f64,
    pub manual: bool,
}

impl Default for PnfOpts {
    fn default() -> Self {
        Self {
            box_size: 1.0,
            auto_box: false,
            reversal: 3,
            method: Method::HighLow,
            scale: ScaleKind::Pct,
            shift: 0,
            analysis: false,
            max_cell: 13.0,
            axis: true,
            zoom: 1.0,
            voff: 0.0,
            view: None,
        }
    }
}

impl PnfOpts {
    pub fn label(&self) -> String {
        let b = if self.scale == ScaleKind::Pct {
            format!("{} %", self.box_size)
        } else {
            format!("{}", self.box_size)
        };
        format!(
            "box {b}{} × {} · {}",
            if self.auto_box { " auto" } else { "" },
            self.reversal,
            self.method.as_str()
        )
    }
}

#[derive(Clone, Default)]
pub struct PnfSnap {
    pub bars: Rc<Vec<Bar>>,
    pub px: f64,
    pub hover_price: Option<f64>,
    pub picked: Option<usize>,
    /// A time span from the candles: the columns that cover it are highlighted.
    pub highlight: Option<(i64, i64)>,
    /// Progress of the newest mark being drawn (0..1), for the stroke-in animation.
    pub draw_last: f32,
    /// The close before the session, the reference of the percentages.
    pub prev: f64,
    pub levels: Vec<Level>,
    pub hover_level: Option<usize>,
    pub hits: Rc<RefCell<Vec<LevelHit>>>,
    /// The pointer on this chart (window coordinates).
    pub pointer: Option<(f32, f32)>,
    /// Columns picked by a drag: (first, last).
    pub cols_sel: Option<(usize, usize)>,
    /// The times of the symbol's news: a mark under each column that has some.
    pub news: Vec<i64>,
    /// A strategy's fills: a B or S tag at the fill's price in the column of its bar.
    pub fills: Vec<crate::Fill>,
    /// The first bar not yet closed (the live bar): its boxes are drawn in pencil, as they
    /// may still go when the bar closes elsewhere.
    pub pencil_from: Option<usize>,
}

/// A signal found by the analysis.
#[derive(Debug, Clone)]
pub struct Signal {
    pub col: usize,
    pub name: &'static str,
    pub buy: bool,
    pub level: i64,
    /// The times the breakout's level held before it gave way (chapter 3's control): the
    /// level's strength.
    pub held: usize,
}

/// What the P&F chart is: built once per input, cached by the view.
pub struct Built {
    pub chart: Chart,
    pub signals: Vec<Signal>,
    /// The main 45-degree lines of chapter 4.
    pub lines: Vec<Line>,
    /// How strong each main line stands at the last bar (touches, near touches, lines
    /// close by), in the order of `lines`.
    pub line_strength: Vec<trendlines::Strength>,
    /// The counts of chapter 5 still open at the last bar.
    pub counts: Vec<Count>,
    /// Open counts whose targets lie within 2% of each other at the last bar (chapter 5's
    /// clusters): a target area likelier than one count's.
    pub clusters: Vec<Vec<Count>>,
    /// How the chart's own counts did up to the last bar: met, negated, open.
    pub record: counts::Record,
    /// The fulcrums of chapter 3: a congestion a catapult broke out of, confirmed or failed.
    pub fulcrums: Vec<patterns::Fulcrum>,
    pub box_used: f64,
    /// For each column, the bar at which each of its boxes was filled, from its lowest
    /// level up (`added[column][level - lo]`): the month marks and the pencil boxes.
    pub added: Vec<Vec<usize>>,
}

/// How close open counts' targets lie to make a cluster, in percent.
const CLUSTER_PCT: f64 = 2.0;

pub fn build(bars: &[Bar], o: &PnfOpts) -> Option<Built> {
    let close: Vec<f64> = bars.iter().map(|b| b.c).collect();
    let high: Vec<f64> = bars.iter().map(|b| b.h).collect();
    let low: Vec<f64> = bars.iter().map(|b| b.l).collect();
    let open: Vec<f64> = bars.iter().map(|b| b.o).collect();
    let mut bx = o.box_size;
    if o.auto_box {
        let a = ta::atr_box(&high, &low, &close, 14, 1.0)?;
        bx = if o.scale == ScaleKind::Pct {
            (a / close.last().copied().unwrap_or(1.0) * 100.0 * 100.0).round() / 100.0
        } else {
            a
        };
        bx = bx.max(0.01);
    }
    let chart = norsty_pnf::build(
        Series { close: &close, high: Some(&high), low: Some(&low), open: Some(&open) },
        bx,
        o.reversal,
        o.method,
        o.scale,
    )
    .ok()?;
    let events = patterns::find(&chart, &Rules::default());
    let lines = trendlines::main_lines(&chart, &events);
    let last = chart.columns.last().map_or(0, |c| c.i1);
    let internals = trendlines::internal_lines(&chart, &lines);
    let all_lines: Vec<Line> = lines.iter().chain(&internals).copied().collect();
    let line_strength =
        lines.iter().map(|line| trendlines::strength(&chart, line, &all_lines, last)).collect();
    let all_counts = counts::find(&chart, &events);
    let record = counts::record_at(&all_counts, last);
    let clusters = counts::clusters(&chart, &all_counts, last, CLUSTER_PCT);
    let counts = all_counts.into_iter().filter(|c| c.open_at(last)).collect();
    let fulcrums = patterns::fulcrums(&chart, &events);
    let signals = analyse(&chart, &events);
    let added = added_at(&chart, bars, o.method);
    Some(Built {
        chart,
        signals,
        lines,
        line_strength,
        counts,
        clusters,
        record,
        fulcrums,
        box_used: bx,
        added,
    })
}

/// The month of each box that is the first filled in its month, by `(column, level)`.
fn month_boxes(bt: &Built, bars: &[Bar]) -> std::collections::HashMap<(usize, i64), u32> {
    let mut out = std::collections::HashMap::new();
    let mut last_month = None;
    for (c, col) in bt.chart.columns.iter().enumerate() {
        let Some(added) = bt.added.get(c) else { continue };
        let levels: Vec<i64> = if col.is_x() {
            (col.lo..=col.hi).collect()
        } else {
            (col.lo..=col.hi).rev().collect()
        };
        for lv in levels {
            let Some(bar) = usize::try_from(lv - col.lo)
                .ok()
                .and_then(|j| added.get(j))
                .and_then(|k| bars.get(*k))
            else {
                continue;
            };
            let (_, month, _) = nt_data::cal::civil(nt_data::cal::ny_day(bar.t));
            if last_month.is_some_and(|m| m != month) {
                out.insert((c, lv), month);
            }
            last_month = Some(month);
        }
    }
    out
}

/// The book's month mark: 1 to 9, then A, B and C for October to December.
fn month_char(month: u32) -> String {
    match month {
        10 => "A".to_owned(),
        11 => "B".to_owned(),
        12 => "C".to_owned(),
        m => m.to_string(),
    }
}

/// The bar at which each box of each column was filled, replayed from the bars: an X box
/// when the bar's high (its close on a close-only chart) reached its level, an O box when
/// the low reached it. A box the replay cannot place keeps the column's last bar.
fn added_at(chart: &Chart, bars: &[Bar], method: Method) -> Vec<Vec<usize>> {
    let close_only = method == Method::Close;
    chart
        .columns
        .iter()
        .map(|col| {
            let n = usize::try_from(col.size()).unwrap_or(0);
            let mut at = vec![col.i1; n];
            // The far edge reached so far, as an offset from `lo` (X) or `hi` (O).
            let mut reached: Option<i64> = None;
            for (k, bar) in bars.iter().enumerate().take(col.i1 + 1).skip(col.i0) {
                let edge = if col.is_x() {
                    let p = if close_only { bar.c } else { bar.h };
                    chart.scale.floor(p).clamp(col.lo, col.hi) - col.lo
                } else {
                    let p = if close_only { bar.c } else { bar.l };
                    col.hi - chart.scale.ceil(p).clamp(col.lo, col.hi)
                };
                let from = reached.map_or(0, |r| r + 1);
                for offset in from..=edge {
                    let index = if col.is_x() { offset } else { col.hi - col.lo - offset };
                    if let Some(slot) = usize::try_from(index).ok().and_then(|i| at.get_mut(i)) {
                        *slot = k;
                    }
                }
                reached = Some(reached.map_or(edge, |r| r.max(edge)));
            }
            at
        })
        .collect()
}

/// The chapter-3 events as labels on the chart.
pub fn analyse(chart: &Chart, events: &[Event]) -> Vec<Signal> {
    events
        .iter()
        .map(|e| Signal {
            col: e.column,
            name: label(e),
            buy: e.side == Side::Buy,
            level: e.level,
            held: patterns::control(chart, events, e).held,
        })
        .collect()
}

/// The bars turned upside down for the user's own eye (chapter 6's flip): every rise a
/// fall of the same size, highs and lows trading places. On a percent scale a price `p`
/// becomes `lo × hi / p`, on points `lo + hi − p`, so the range maps onto itself.
#[must_use]
pub fn flipped(bars: &[Bar], scale: ScaleKind) -> Vec<Bar> {
    let lo = bars.iter().map(|b| b.l).filter(|p| *p > 0.0).fold(f64::MAX, f64::min);
    let hi = bars.iter().map(|b| b.h).fold(f64::MIN, f64::max);
    if bars.is_empty() || lo > hi {
        return bars.to_vec();
    }
    let mirror = |p: f64| match scale {
        ScaleKind::Pct => lo * hi / p.max(1e-9),
        ScaleKind::Fixed => lo + hi - p,
    };
    bars.iter()
        .map(|b| Bar {
            t: b.t,
            o: mirror(b.o),
            h: mirror(b.l),
            l: mirror(b.h),
            c: mirror(b.c),
            v: b.v,
        })
        .collect()
}

const fn label(e: &Event) -> &'static str {
    let buy = matches!(e.side, Side::Buy);
    match e.pattern {
        Pattern::Double => {
            if buy {
                "DT BUY"
            } else {
                "DB SELL"
            }
        }
        Pattern::Triple => {
            if buy {
                "TT BUY"
            } else {
                "TB SELL"
            }
        }
        Pattern::Multiple { .. } => {
            if buy {
                "MT BUY"
            } else {
                "MB SELL"
            }
        }
        Pattern::Catapult => "CATAPULT",
        Pattern::Trap => {
            if buy {
                "BEAR TRAP"
            } else {
                "BULL TRAP"
            }
        }
        Pattern::Broadening => "BROADENING",
        Pattern::PatternReversed { .. } => "REVERSED",
        Pattern::Pole { .. } => {
            if buy {
                "LOW POLE"
            } else {
                "HIGH POLE"
            }
        }
        Pattern::SemiCatapult { .. } => "SEMI-CAT",
    }
}

/// The newest open count of chapter 5: (target level, column, buy).
pub fn count(bt: &Built) -> Option<(i64, usize, bool)> {
    let c = bt.counts.iter().max_by_key(|c| c.established)?;
    Some((c.target, c.column, c.side == Side::Buy))
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PnfGeo {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub x0: f32,
    pub cell: f32,
    pub first: usize,
    pub ncols: usize,
    pub lo: i64,
    pub bottom: f32,
    pub ln_r: f64,
    pub fixed_box: f64,
    pub pct: bool,
    /// The first column at the left edge (fractional) and the full height with the axis.
    pub fstart: f64,
    pub full_h: f32,
    pub yc: f64,
}

impl PnfGeo {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
    pub fn on_price_axis(&self, x: f32, y: f32) -> bool {
        x > self.x + self.w && y >= self.y && y <= self.y + self.h
    }
    pub fn on_time_axis(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y > self.y + self.h && y <= self.y + self.full_h
    }
    /// The column position under x (fractional).
    pub fn item_at(&self, x: f32) -> f64 {
        self.fstart + f64::from((x - self.x) / self.cell.max(1e-3))
    }
    /// The box level under y (fractional).
    pub fn level_f(&self, y: f32) -> f64 {
        self.level_at(y)
    }
    pub fn level_at(&self, y: f32) -> f64 {
        f64::from(self.bottom - y) / f64::from(self.cell) + self.lo as f64 - 0.5
    }
    pub fn price_at(&self, y: f32) -> f64 {
        let lv = self.level_at(y);
        if self.pct { (lv * self.ln_r).exp() } else { lv * self.fixed_box }
    }
    /// The column under x (absolute index into the chart's columns).
    pub fn col_at(&self, x: f32) -> Option<usize> {
        if self.cell <= 0.0 || x < self.x0 {
            return None;
        }
        let i = ((x - self.x0) / self.cell) as usize;
        (i < self.ncols).then_some(self.first + i)
    }
}

pub fn pnf(
    snap: Rc<PnfSnap>,
    built: Rc<RefCell<Option<Built>>>,
    o: Rc<PnfOpts>,
    geo: Rc<Cell<PnfGeo>>,
) -> impl IntoElement {
    paint(move |b, w, cx| {
        if let Some(bt) = built.borrow().as_ref() {
            paint_pnf(b, w, cx, &snap, bt, &o, &geo)
        }
    })
    .size_full()
}

fn paint_pnf(
    b: Bounds<Pixels>,
    w: &mut Window,
    cx: &mut App,
    s: &PnfSnap,
    bt: &Built,
    o: &PnfOpts,
    geo: &Cell<PnfGeo>,
) {
    let ch = &bt.chart;
    let (x, y, wd, h) = origin(&b);
    if ch.columns.is_empty() {
        return;
    }
    let axis = if o.axis { 62.0 } else { 0.0 };
    let pw = wd - axis;
    let full_h = h;
    let pct = ch.scale.kind == ScaleKind::Pct;
    let ln_r = (ch.scale.box_size / 100.0).ln_1p();
    let ncol_all = ch.columns.len();
    let (first, total, cell, lo, hi, bottom, x0, last_lv, fstart, ycv, h);
    if let Some(v) = o.view {
        // The eased view: the cell from the columns across, the rows around the middle level.
        h = full_h - 18.0;
        cell = (pw / v.span.max(1.0) as f32).max(1.0);
        fstart = v.start;
        // A view past the columns (left from another chart) shows the last one, never panics.
        first = (v.start.floor().max(0.0) as usize).min(ncol_all - 1);
        total = ((v.start + v.span).ceil().max(0.0) as usize).min(ncol_all).max(first + 1);
        last_lv =
            if s.px > 0.0 { ch.scale.level(s.px) } else { ch.columns[ncol_all - 1].hi as f64 };
        ycv = v.yc;
        let rows = f64::from(h / cell);
        lo = (v.yc - rows / 2.0).floor() as i64 - 2;
        hi = (v.yc + rows / 2.0).ceil() as i64 + 2;
        bottom = y + h / 2.0 + ((v.yc - lo as f64 + 0.5) as f32) * cell;
        x0 = x + ((first as f64 - v.start) as f32) * cell;
    } else {
        h = full_h;
        let t_all = ncol_all.saturating_sub(o.shift.min(ncol_all - 1));
        total = t_all;
        last_lv = if o.shift == 0 && s.px > 0.0 {
            ch.scale.level(s.px)
        } else {
            ch.columns[total - 1].hi as f64
        };
        // Two passes: the number of columns that fit sets the range, the range sets the cell.
        let mut c: f32 = o.max_cell;
        let mut f = 0;
        let (mut l, mut hh) = (0i64, 0i64);
        for _ in 0..3 {
            let n = ((pw / c).floor() as usize).saturating_sub(2).max(1);
            f = total.saturating_sub(n);
            l = ch.columns[f..total]
                .iter()
                .map(|c| c.lo)
                .min()
                .unwrap_or(0)
                .min(last_lv.floor() as i64);
            hh = ch.columns[f..total]
                .iter()
                .map(|c| c.hi)
                .max()
                .unwrap_or(0)
                .max(last_lv.ceil() as i64);
            c = (h / (hh - l + 4) as f32).clamp(3.0, o.max_cell);
        }
        if (o.zoom - 1.0).abs() > 1e-3 {
            c = (c * o.zoom).clamp(2.0, 90.0);
            let n = ((pw / c).floor() as usize).saturating_sub(2).max(1);
            f = total.saturating_sub(n);
            l = ch.columns[f..total]
                .iter()
                .map(|c| c.lo)
                .min()
                .unwrap_or(0)
                .min(last_lv.floor() as i64);
            hh = ch.columns[f..total]
                .iter()
                .map(|c| c.hi)
                .max()
                .unwrap_or(0)
                .max(last_lv.ceil() as i64);
        }
        let span = (hh - l + 1) as f32 * c;
        let bt = y + h - (h - span) / 2.0 + o.voff * c;
        let extra = if (o.zoom - 1.0).abs() > 1e-3 || o.voff != 0.0 {
            (h / c).ceil() as i64 + o.voff.abs().ceil() as i64
        } else {
            0
        };
        cell = c;
        first = f;
        lo = l - extra;
        hi = hh + extra;
        bottom = bt + extra as f32 * c;
        let nc = total - first;
        x0 = x + pw - (nc as f32 + 1.0) * cell;
        fstart = first as f64 - f64::from((x0 - x) / cell);
        ycv = (lo + hi) as f64 / 2.0;
    }
    let yc = |lv: f64| bottom - ((lv - lo as f64) as f32 + 0.5) * cell;
    let ncols = total - first;
    let live_edge = total == ncol_all && (o.view.is_some() || o.shift == 0);
    geo.set(PnfGeo {
        x,
        y,
        w: pw,
        h,
        x0,
        cell,
        first,
        ncols,
        lo,
        bottom,
        ln_r,
        fixed_box: ch.scale.box_size,
        pct,
        fstart,
        full_h,
        yc: ycv,
    });
    let refp = if s.prev > 0.0 {
        s.prev
    } else {
        s.bars.get(s.bars.len().saturating_sub(2)).map_or(0.0, |b| b.c)
    };

    w.with_content_mask(
        Some(ContentMask { bounds: Bounds::new(b.origin, size(px(wd), px(h))) }),
        |w| {
            // Columns picked by a drag.
            if let Some((a, z)) = s.cols_sel {
                let (a, z) = (a.max(first), z.min(total.saturating_sub(1)));
                if a <= z {
                    let xa = x0 + (a - first) as f32 * cell;
                    let xz = x0 + (z + 1 - first) as f32 * cell;
                    rect(w, xa, y, xz - xa, h, t::alpha(t::acc_hi(), 0.07));
                    vline(w, xa, y, y + h, 1.0, t::alpha(t::acc_hi(), crate::candles::SEL_EDGE));
                    vline(w, xz, y, y + h, 1.0, t::alpha(t::acc_hi(), crate::candles::SEL_EDGE));
                }
            }
            // Highlighted columns (from a candle selection) and the picked column.
            if let Some((t0, t1)) = s.highlight {
                let lit: Vec<usize> = (first..total)
                    .filter(|&i| {
                        let c = &ch.columns[i];
                        let (a, z) = (
                            s.bars.get(c.i0).map_or(0, |b| b.t),
                            s.bars.get(c.i1).map_or(0, |b| b.t),
                        );
                        z >= t0 && a <= t1
                    })
                    .collect();
                for &i in &lit {
                    rect(w, x0 + (i - first) as f32 * cell, y, cell, h, t::c(0.09));
                }
                if let (Some(&a), Some(&z)) = (lit.first(), lit.last()) {
                    let xa = x0 + (a - first) as f32 * cell;
                    let xz = x0 + (z + 1 - first) as f32 * cell;
                    vline(w, xa, y, y + h, 1.0, t::alpha(t::acc_hi(), crate::candles::SEL_EDGE));
                    vline(w, xz, y, y + h, 1.0, t::alpha(t::acc_hi(), crate::candles::SEL_EDGE));
                }
            }
            if let Some(p) = s.picked.filter(|p| (first..total).contains(p)) {
                let cxp = x0 + (p - first) as f32 * cell;
                rect(w, cxp, y, cell, h, t::alpha(t::acc_hi(), 0.08));
                vline(w, cxp, y, y + h, 1.0, t::alpha(t::acc_hi(), crate::candles::SEL_EDGE));
                vline(
                    w,
                    cxp + cell,
                    y,
                    y + h,
                    1.0,
                    t::alpha(t::acc_hi(), crate::candles::SEL_EDGE),
                );
            }
            // Grid: every box faint, every fifth stronger; the price on the axis where it fits.
            // About one price every 48 px, on a round step of boxes, as on the candles.
            let every = {
                let raw = ((48.0 / cell).ceil() as i64).max(1);
                [1i64, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000]
                    .into_iter()
                    .find(|n| *n >= raw)
                    .unwrap_or(raw)
            };
            // The dot grid belongs to the chart (the user, 2026-12-07): a dot at each box
            // corner, box level by column, so it pans and zooms with the boxes; when boxes
            // get small only every n-th corner keeps its dot (about one per 12 px).
            let thin = ((12.0 / cell).ceil() as i64).max(1);
            let dot = t::c(0.20);
            let mut k = 0i64;
            loop {
                let gx = x0 + k as f32 * cell;
                if gx > x + pw {
                    break;
                }
                if gx >= x && k.rem_euclid(thin) == 0 {
                    for lv in (lo - 1)..=hi {
                        let gy = yc(lv as f64) - cell / 2.0;
                        if lv.rem_euclid(thin) == 0 && gy >= y && gy <= y + h {
                            rect(w, gx - 0.75, gy - 0.75, 1.5, 1.5, dot);
                        }
                    }
                }
                k += 1;
            }
            for lv in lo..=hi {
                let yy = yc(lv as f64) + cell / 2.0;
                if o.axis && lv.rem_euclid(every) == 0 && yy > y + 4.0 && yy < y + h - 4.0 {
                    Label::new(w, fmt_px(ch.scale.price(lv)), 10.5, t::text_a(0.7), MONO).paint(
                        w,
                        cx,
                        x + pw + 8.0,
                        yc(lv as f64) - 6.5,
                    );
                }
            }
            // News under the columns: a mark under each column that has some.
            if !s.news.is_empty() {
                for i in first..total {
                    let c = &ch.columns[i];
                    let (a, z) = (
                        s.bars.get(c.i0).map_or(0, |b| b.t),
                        s.bars.get(c.i1).map_or(i64::MIN, |b| b.t + 86_400),
                    );
                    if s.news.iter().any(|t| *t >= a && *t < z) {
                        let cxp = x0 + (i - first) as f32 * cell + cell / 2.0;
                        rect(w, cxp - 2.0, y + h - 7.0, 4.0, 4.0, t::alpha(t::info(), 0.85));
                    }
                }
            }
            // Fills: a B or S tag at the price, in the column whose bars hold the fill's time.
            for f in &s.fills {
                let Some(i) = (first..total)
                    .rev()
                    .find(|i| s.bars.get(ch.columns[*i].i0).is_some_and(|b| b.t <= f.t))
                else {
                    continue;
                };
                let c = if f.buy { t::up_c() } else { t::down_c() };
                let side = cell.clamp(9.0, 14.0);
                let cxp = x0 + (i - first) as f32 * cell + cell / 2.0;
                let yy = yc(ch.scale.level(f.price)) - side / 2.0;
                rect(w, cxp - side / 2.0, yy, side, side, c);
                Label::new(w, if f.buy { "B" } else { "S" }, side * 0.72, t::bg0(), MONO).paint(
                    w,
                    cx,
                    cxp - side * 0.22,
                    yy + side * 0.1,
                );
            }
            // The main 45-degree lines of chapter 4, from their start to their break (or the edge).
            if o.analysis {
                for line in &bt.lines {
                    let end = line.broken.map_or(total, |b| (b.column + 1).min(total));
                    let start = line.column.max(first);
                    if end <= start {
                        continue;
                    }
                    let pts: Vec<(f32, f32)> = (start..end)
                        .map(|k| {
                            (x0 + (k - first) as f32 * cell + cell / 2.0, yc(line.at(k) as f64))
                        })
                        .collect();
                    let c = match line.trend {
                        Trend::Bull => t::up_c(),
                        Trend::Bear => t::down_c(),
                    };
                    let alpha = if line.broken.is_some() { 0.25 } else { 0.55 };
                    poly(w, &pts, 1.0, t::alpha(c, alpha));
                }
                // How strong each standing line is (chapter 4): its touches and near touches.
                for (line, strength) in bt.lines.iter().zip(&bt.line_strength) {
                    let reached = strength.touches + strength.near;
                    if line.broken.is_some() || reached == 0 || cell < 6.0 || total == 0 {
                        continue;
                    }
                    let k = total - 1;
                    let (lx, ly) = (x0 + (k - first) as f32 * cell + cell, yc(line.at(k) as f64));
                    let c = match line.trend {
                        Trend::Bull => t::up_c(),
                        Trend::Bear => t::down_c(),
                    };
                    let mut text = format!("45° · {} touch", strength.touches);
                    if strength.touches != 1 {
                        text.push_str("es");
                    }
                    if strength.near > 0 {
                        text.push_str(&format!(" · {} near", strength.near));
                    }
                    let label = Label::new(w, text, 8.5, t::alpha(c, 0.8), MONO);
                    let lx = lx.min(x + pw - label.width() - 4.0);
                    label.paint(
                        w,
                        cx,
                        lx,
                        ly + if line.trend == Trend::Bull { 4.0 } else { -14.0 },
                    );
                }
                // The fulcrums (chapter 3): the congestion a catapult broke out of, framed;
                // green or red by its side, faint once it failed.
                for fulcrum in &bt.fulcrums {
                    let g = &fulcrum.congestion;
                    if g.last < first || g.first >= total {
                        continue;
                    }
                    let buy = fulcrum.catapult.side == Side::Buy;
                    let colour = if buy { t::up_c() } else { t::down_c() };
                    let alpha = if fulcrum.failed.is_some() { 0.25 } else { 0.6 };
                    let left = x0 + (g.first.max(first) - first) as f32 * cell;
                    let right = x0 + (g.last.min(total - 1) + 1 - first) as f32 * cell;
                    let (top, bottom) =
                        (yc(g.hi as f64) - cell / 2.0, yc(g.lo as f64) + cell / 2.0);
                    let edge = t::alpha(colour, alpha);
                    hline(w, left, right, top, 1.0, edge);
                    hline(w, left, right, bottom, 1.0, edge);
                    vline(w, left, top, bottom, 1.0, edge);
                    vline(w, right, top, bottom, 1.0, edge);
                    if cell >= 7.0 {
                        let state = if fulcrum.failed.is_some() {
                            " · FAILED"
                        } else if fulcrum.confirmed.is_some() {
                            " · CONFIRMED"
                        } else {
                            ""
                        };
                        Label::new(w, format!("FULCRUM{state}"), 8.0, edge, MONO).paint(
                            w,
                            cx,
                            left + 2.0,
                            if buy { bottom + 2.0 } else { top - 11.0 },
                        );
                    }
                }
            }
            // The book's month marks: the first box filled in a month shows the month (1 to
            // 9, then A, B, C) in place of its X or O.
            let months = month_boxes(bt, &s.bars);
            // Columns.
            let m = (cell * 0.18).max(1.0);
            for (i, col) in ch.columns[first..total].iter().enumerate() {
                let cxp = x0 + i as f32 * cell;
                let is_last = first + i + 1 == total && live_edge;
                let marks = col.marks();
                let nm = marks.len();
                let added = bt.added.get(first + i);
                for (k, (lv, kind)) in marks.into_iter().enumerate() {
                    let top = yc(lv as f64) - cell / 2.0;
                    let filled_at = usize::try_from(lv - col.lo)
                        .ok()
                        .and_then(|j| added.and_then(|a| a.get(j)).copied());
                    let pencil = s.pencil_from.zip(filled_at).is_some_and(|(p, a)| a >= p);
                    let va = if pencil { 0.35 } else { 1.0 };
                    if cell >= 8.0
                        && let Some(month) = months.get(&(first + i, lv))
                    {
                        let c = if kind == Kind::X { t::up_c() } else { t::down_c() };
                        Label::new(w, month_char(*month), cell * 0.82, t::alpha(c, va), MONO)
                            .paint(w, cx, cxp + cell * 0.22, top + cell * 0.04);
                        continue;
                    }
                    // The newest mark strokes in.
                    let newest =
                        is_last && ((col.is_x() && k + 1 == nm) || (!col.is_x() && k + 1 == nm));
                    let prog = if newest { s.draw_last.clamp(0.0, 1.0) } else { 1.0 };
                    if cell < 4.0 {
                        rect(
                            w,
                            cxp + 0.5,
                            top + 0.5,
                            cell - 1.0,
                            cell - 1.0,
                            if kind == Kind::X {
                                t::alpha(t::up_c(), va)
                            } else {
                                t::alpha(t::down_c(), 0.85 * va)
                            },
                        );
                        continue;
                    }
                    match kind {
                        Kind::X => {
                            let c = t::alpha(t::up_c(), va);
                            let p1 = prog.min(0.5) * 2.0;
                            let p2 = ((prog - 0.5) * 2.0).clamp(0.0, 1.0);
                            let (ax, ay, bx, by) =
                                (cxp + m, top + m, cxp + cell - m, top + cell - m);
                            poly(
                                w,
                                &[(ax, ay), (ax + (bx - ax) * p1, ay + (by - ay) * p1)],
                                1.4,
                                c,
                            );
                            if p2 > 0.0 {
                                poly(
                                    w,
                                    &[(bx, ay), (bx + (ax - bx) * p2, ay + (by - ay) * p2)],
                                    1.4,
                                    c,
                                );
                            }
                        }
                        Kind::O => {
                            let r = cell / 2.0 - m;
                            poly(
                                w,
                                &arc_pts(
                                    (cxp + cell / 2.0, top + cell / 2.0),
                                    r,
                                    -std::f32::consts::FRAC_PI_2,
                                    std::f32::consts::TAU * prog,
                                ),
                                1.3,
                                t::alpha(t::down_c(), 0.9 * va),
                            );
                        }
                    }
                }
            }
            // Signals and the count.
            if o.analysis {
                for sg in bt.signals.iter().filter(|sg| sg.col >= first && sg.col < total) {
                    let cxp = x0 + (sg.col - first) as f32 * cell + cell / 2.0;
                    let yy = yc(sg.level as f64) + if sg.buy { -cell * 0.9 } else { cell * 0.9 };
                    let c = if sg.buy { t::up_c() } else { t::down_c() };
                    if cell >= 7.0 && sg.col + 6 >= total {
                        // A level that held before it broke is a stronger breakout.
                        // One hold is every double top's; two or more make a strong level.
                        let name = if sg.held >= 2 {
                            format!("{} · HELD {}", sg.name, sg.held)
                        } else {
                            sg.name.to_owned()
                        };
                        Label::new(w, name, 8.5, c, MONO).paint(
                            w,
                            cx,
                            cxp - 12.0,
                            if sg.buy { yy - 10.0 } else { yy + 2.0 },
                        );
                    }
                    rect(w, cxp - 1.5, yy - 1.5, 3.0, 3.0, c);
                }
                // The clusters of open targets on the price axis (plan V6): a strip at the
                // plot's right edge over the range of each cluster, with its size.
                for cluster in &bt.clusters {
                    let (lo, hi) = cluster.iter().fold((i64::MAX, i64::MIN), |(lo, hi), c| {
                        (lo.min(c.target), hi.max(c.target))
                    });
                    let buys = cluster.iter().filter(|c| c.side == Side::Buy).count();
                    let colour = if buys * 2 >= cluster.len() { t::up_c() } else { t::down_c() };
                    let (top, bottom) = (yc(hi as f64) - cell / 2.0, yc(lo as f64) + cell / 2.0);
                    if bottom < y || top > y + h {
                        continue;
                    }
                    rect(w, x + pw - 6.0, top, 6.0, bottom - top, t::alpha(colour, 0.7));
                    let label = Label::new(
                        w,
                        format!("{} COUNTS {}", cluster.len(), fmt_px(ch.scale.price(lo))),
                        8.5,
                        colour,
                        MONO,
                    );
                    let lw = label.width();
                    label.paint(w, cx, x + pw - 10.0 - lw, top.max(y) - 1.0);
                }
                // The counter's record on this chart (chapter 5): how its counts did so far.
                let record = bt.record;
                if record.met + record.negated + record.open > 0 {
                    let rate = record
                        .hit_rate()
                        .map_or_else(String::new, |r| format!(" · {:.0}% met", r * 100.0));
                    Label::new(
                        w,
                        format!(
                            "COUNTS: {} MET · {} NEGATED · {} OPEN{rate}",
                            record.met, record.negated, record.open
                        ),
                        8.5,
                        t::faint(),
                        MONO,
                    )
                    .paint(w, cx, x + 6.0, y + h - 30.0);
                }
                // The open counts of chapter 5 as bands at their targets, the newest three:
                // active once the entry level filled, else waiting for it (its level dashed).
                let mut open: Vec<&Count> = bt.counts.iter().collect();
                open.sort_by_key(|c| std::cmp::Reverse(c.established));
                for c in open.into_iter().take(3) {
                    let col = c.column.max(first);
                    if col >= total {
                        continue;
                    }
                    let buy = c.side == Side::Buy;
                    let colour = if buy { t::up_c() } else { t::down_c() };
                    let cxp = x0 + (col - first) as f32 * cell;
                    let yy = yc(c.target as f64);
                    rect(w, cxp, yy - cell / 2.0, x + pw - cxp, cell, t::alpha(colour, 0.12));
                    hline(w, cxp, x + pw, yy - cell / 2.0, 1.0, t::alpha(colour, 0.45));
                    hline(w, cxp, x + pw, yy + cell / 2.0, 1.0, t::alpha(colour, 0.45));
                    let state = if c.activated.is_some() {
                        "ACTIVE".to_owned()
                    } else {
                        let ey = yc(c.entry as f64);
                        dashed(w, (cxp, ey), (x + pw, ey), 1.0, t::alpha(colour, 0.35));
                        format!("WAITING FOR {}", fmt_px(ch.scale.price(c.entry)))
                    };
                    let label = Label::new(
                        w,
                        format!(
                            "COUNT {} {} · {state}",
                            if buy { "UP" } else { "DOWN" },
                            fmt_px(ch.scale.price(c.target))
                        ),
                        9.0,
                        colour,
                        MONO,
                    );
                    // Near the right edge the label ends at the edge instead of running off it.
                    let lx = (cxp + 4.0).min(x + pw - label.width() - 4.0).max(x);
                    label.paint(w, cx, lx, yy - cell / 2.0 - 12.0);
                }
            }
            // The last price across the plot.
            let last_y =
                (live_edge && s.px > 0.0).then(|| yc(last_lv)).filter(|ly| *ly > y && *ly < y + h);
            if let Some(ly) = last_y {
                let mut xx = x;
                while xx < x + pw {
                    hline(w, xx, (xx + 3.0).min(x + pw), ly, 1.0, t::c(0.45));
                    xx += 9.0;
                }
            }
            // Positions, orders and the expected move.
            let yp = |p: f64| yc(ch.scale.level(p.max(1e-9)));
            let x_from = |tm: i64| {
                let k = (first..total)
                    .find(|&i| s.bars.get(ch.columns[i].i1).is_some_and(|b| b.t >= tm))?;
                Some(x0 + (k - first) as f32 * cell)
            };
            let plot =
                Plot { left: x, right: x + pw, top: y, bottom: y + h, y_of: &yp, x_from: &x_from };
            let hits = levels::draw_levels(w, cx, &s.levels, &plot, last_y, s.hover_level);
            if let Some(ly) = last_y
                && o.axis
            {
                tag(w, cx, x + pw + 2.0, ly, fmt_px(s.px), t::acc(), t::bg0());
                if refp > 0.0 {
                    let up = s.px >= refp;
                    Label::new(
                        w,
                        t::pct(s.px / refp - 1.0, 2),
                        9.5,
                        if up { t::up_c() } else { t::down_c() },
                        MONO,
                    )
                    .paint(w, cx, x + pw + 6.0, ly + 9.0);
                }
            }
            // The crosshair: full with tags where the pointer is; the other chart's price line.
            let mine = s
                .pointer
                .filter(|(px_, py_)| *px_ >= x && *px_ <= x + pw && *py_ >= y && *py_ <= y + h);
            if let Some((mx, my)) = mine {
                let g = geo.get();
                let col = g.col_at(mx);
                let cxp = col.map_or(mx, |c| x0 + (c - first) as f32 * cell + cell / 2.0);
                let chc = t::c(0.35);
                levels::cross_v(w, cxp, y, y + h, chc);
                levels::cross_h(w, x, x + pw, my, chc);
                let p = g.price_at(my);
                if o.axis {
                    tag(w, cx, x + pw + 2.0, my, fmt_px(p), t::bg2(), t::text());
                }
                if refp > 0.0 {
                    let l = Label::new(w, t::pct(p / refp - 1.0, 2), 9.5, t::text(), MONO);
                    rect(w, x, my - 8.0, l.width() + 8.0, 16.0, t::bg2());
                    l.paint(w, cx, x + 4.0, my - 6.5);
                }
                if let Some(c) = col
                    && o.view.is_some()
                {
                    let cc = &ch.columns[c];
                    let (a, z) = (
                        s.bars.get(cc.i0).map_or(0, |b| b.t),
                        s.bars.get(cc.i1).map_or(0, |b| b.t),
                    );
                    levels::boxed(
                        w,
                        cx,
                        format!("{} → {} · {} boxes", t::day(a), t::day(z), cc.size()),
                        cxp,
                        y + h + 1.0,
                        0.5,
                        t::bg2(),
                        t::text(),
                        Some(x + pw),
                    );
                }
            } else if let Some(p) = s.hover_price {
                let hy = yc(ch.scale.level(p));
                if hy > y && hy < y + h {
                    levels::cross_h(w, x, x + pw, hy, t::c(0.3));
                    if o.axis {
                        tag(w, cx, x + pw + 2.0, hy, fmt_px(p), t::bg1(), t::text());
                    }
                }
            }
            if let Some(hl) = s.hover_level
                && let Some(hit) = hits.iter().find(|h| h.idx == hl)
                && let Some(l) = s.levels.get(hl)
            {
                levels::draw_level_detail(w, cx, hit, l, x, y, y + h);
            }
            *s.hits.borrow_mut() = hits;
            if o.axis && o.view.is_some_and(|v| v.manual) {
                let l = Label::new(w, "AUTO", 9.5, t::acc_hi(), MONO);
                rect(w, x + pw + 3.0, y + h - 19.0, 56.0, 16.0, t::alpha(t::bg2(), 0.95));
                l.paint(w, cx, x + pw + 3.0 + (56.0 - l.width()) / 2.0, y + h - 17.5);
            }
        },
    );

    // The time axis under the columns: months, and years where they turn.
    if o.view.is_some() && o.axis {
        w.with_content_mask(
            Some(ContentMask { bounds: Bounds::new(b.origin, size(px(pw), px(full_h))) }),
            |w| {
                hline(w, x, x + pw, y + h, 1.0, t::c(0.12));
                let mut last_x = f32::MIN;
                let mut prev: Option<(i64, u32)> = None;
                for i in first..total {
                    let Some(bar) = s.bars.get(ch.columns[i].i0) else { continue };
                    let (yy, m, _) = nt_data::cal::civil(nt_data::cal::ny_day(bar.t));
                    if let Some((py, pm)) = prev
                        && (pm != m || py != yy)
                    {
                        let xx = x0 + (i - first) as f32 * cell;
                        let year = py != yy;
                        let every_month = cell * 3.0 > 20.0;
                        if year || every_month {
                            vline(
                                w,
                                xx,
                                y + h,
                                y + h + 5.0,
                                1.0,
                                t::c(if year { 0.4 } else { 0.2 }),
                            );
                            if xx - last_x > 44.0 {
                                let txt = if year {
                                    format!("{yy}")
                                } else {
                                    nt_data::cal::MONTHS[m as usize - 1].to_string()
                                };
                                Label::new(
                                    w,
                                    txt,
                                    9.5,
                                    t::text_a(if year { 0.8 } else { 0.5 }),
                                    MONO,
                                )
                                .paint(
                                    w,
                                    cx,
                                    xx + 2.0,
                                    y + h + 2.0,
                                );
                                last_x = xx;
                            }
                        }
                    }
                    prev = Some((yy, m));
                }
            },
        );
    }
}

/// Price of a level for labels outside the chart.
pub fn price(bt: &Built, lv: i64) -> f64 {
    bt.chart.scale.price(lv)
}

#[cfg(test)]
mod month_tests {
    use super::*;

    /// A steady rise of 1% a day from mid-January into February: one X column whose boxes
    /// are filled day by day, the first box filled in February marked 2.
    #[test]
    fn the_first_box_of_a_month_carries_it() {
        let start = 1_736_899_200; // 2025-01-15 00:00 UTC, a day before the first close.
        let bars: Vec<Bar> = (0..30)
            .map(|i| {
                let c = 100.0 * 1.01f64.powi(i);
                Bar { t: start + 86_400 * (i64::from(i) + 1) + 72_000, o: c, h: c, l: c, c, v: 0.0 }
            })
            .collect();
        let o = PnfOpts {
            box_size: 1.0,
            reversal: 3,
            method: Method::Close,
            scale: ScaleKind::Pct,
            ..Default::default()
        };
        let bt = build(&bars, &o).expect("the chart builds");
        assert_eq!(bt.chart.columns.len(), 1);
        let col = &bt.chart.columns[0];
        let added = &bt.added[0];
        assert!(added.windows(2).all(|w| w[0] <= w[1]), "boxes fill in time order: {added:?}");
        let months = month_boxes(&bt, &bars);
        assert_eq!(months.len(), 1, "{months:?}");
        let (&(c, level), &month) = months.iter().next().expect("one mark");
        assert_eq!((c, month), (0, 2));
        let bar = added[usize::try_from(level - col.lo).expect("in the column")];
        let (_, m, _) = nt_data::cal::civil(nt_data::cal::ny_day(bars[bar].t));
        assert_eq!(m, 2);
        assert_eq!(month_char(10), "A");
    }
}

#[cfg(test)]
mod flip_tests {
    use super::{Bar, ScaleKind, flipped};

    fn bar(t: i64, o: f64, h: f64, l: f64, c: f64) -> Bar {
        Bar { t, o, h, l, c, v: 1.0 }
    }

    #[test]
    fn a_flip_turns_rises_into_falls_and_twice_is_the_bars() {
        let bars = vec![bar(1, 100.0, 104.0, 99.0, 103.0), bar(2, 103.0, 110.0, 102.0, 108.0)];
        for scale in [ScaleKind::Pct, ScaleKind::Fixed] {
            let once = flipped(&bars, scale);
            assert!(once[1].c < once[0].c, "the rise is a fall");
            assert!(once.iter().all(|b| b.h >= b.l && b.h >= b.c && b.l <= b.c));
            // The range maps onto itself.
            let (lo, hi) = (
                once.iter().map(|b| b.l).fold(f64::MAX, f64::min),
                once.iter().map(|b| b.h).fold(f64::MIN, f64::max),
            );
            assert!((lo - 99.0).abs() < 1e-9 && (hi - 110.0).abs() < 1e-9);
            let twice = flipped(&once, scale);
            for (a, b) in twice.iter().zip(&bars) {
                assert!((a.o - b.o).abs() < 1e-9 && (a.h - b.h).abs() < 1e-9);
                assert!((a.l - b.l).abs() < 1e-9 && (a.c - b.c).abs() < 1e-9);
            }
        }
    }
}

#[cfg(test)]
mod built_tests {
    use super::{Bar, PnfOpts, build};
    use norsty_pnf::{Method, ScaleKind};

    /// The facts B10 draws come out of one build consistently: a strength for each main line,
    /// a record whose counts add up, clusters of at least two open counts.
    #[test]
    fn the_new_facts_are_consistent() {
        let mut p = 100.0f64;
        let mut state: u64 = 0x2545_F491_4F6C_DD1D;
        let bars: Vec<Bar> = (0..2000)
            .map(|i| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                p *= 1.0 + ((state >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.04;
                Bar { t: i64::from(i) * 86_400, o: p, h: p * 1.01, l: p * 0.99, c: p, v: 1.0 }
            })
            .collect();
        let o = PnfOpts {
            box_size: 1.0,
            reversal: 3,
            method: Method::HighLow,
            scale: ScaleKind::Pct,
            analysis: true,
            ..Default::default()
        };
        let built = build(&bars, &o).unwrap();
        assert_eq!(built.line_strength.len(), built.lines.len());
        assert!(built.record.met + built.record.negated + built.record.open > 0);
        assert!(built.clusters.iter().all(|c| c.len() >= 2));
        assert!(built.counts.len() <= built.record.open);
        assert!(built.signals.iter().all(|s| s.col < built.chart.columns.len()));
    }
}
