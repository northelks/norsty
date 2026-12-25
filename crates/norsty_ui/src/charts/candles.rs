//! Candles (a port of `candle_chart.dart`): any frame from one minute to a week, the
//! extended hours shaded, our orders and the
//! position's plan, fills, events on the time axis, a strategy's rule lights under the
//! bars, a selected range, a highlighted span, and one crosshair.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::draw::{Label, dashed, hline, origin, paint, poly, polygon, rect, vline};
use crate::format::fmt_px;
use crate::theme::{self as t, MONO};
use crate::{Bar, Tf};
use gpui::{App, Bounds, ContentMask, Hsla, Pixels, Window, prelude::*, px, size};
use norsty_market::sessions::{Day, minute};
use norsty_market::time::{ny_date, zoned};

use crate::charts::levels::{self, Level, LevelHit, Plot};
use crate::charts::{EventMark, Fill, Line, nice_step, tag};

/// The view the chart is drawn with (owned and eased by the view that holds the chart):
/// the first item and the items across, and the price range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CView {
    pub start: f64,
    pub span: f64,
    pub lo: f64,
    pub hi: f64,
    /// The prices were set by hand (an axis drag): the AUTO tag offers to fit them again.
    pub manual: bool,
}

/// What the view tells the chart this frame.
#[derive(Clone, Default)]
pub struct CandleSnap {
    pub bars: Rc<Vec<Bar>>,
    pub tf: Option<Tf>,
    pub px: f64,
    pub open: f64,
    /// The close before the session: the reference of the percentages.
    pub prev: f64,
    pub lines: Vec<Line>,
    /// Positions, orders, the expected move and agents' levels, with tags and details.
    pub levels: Vec<Level>,
    /// The tag the pointer rests on (an index into `levels`).
    pub hover_level: Option<usize>,
    /// The tags as painted, for the mouse.
    pub hits: Rc<RefCell<Vec<LevelHit>>>,
    /// Shaded risk and reward of a plan: (from, to, colour).
    pub bands: Vec<(f64, f64, Hsla)>,
    /// The bid and ask of the open symbol.
    pub quote: Option<(f64, f64)>,
    pub fills: Vec<Fill>,
    pub events: Vec<EventMark>,
    /// Rule lights under bars: (bar time, colour).
    pub lights: Vec<(i64, Hsla)>,
    pub hover_price: Option<f64>,
    pub hover_t: Option<i64>,
    /// The pointer on this chart (window coordinates): the full crosshair with its tags.
    pub pointer: Option<(f32, f32)>,
    /// Bars selected (indices into `bars`).
    pub selection: Option<(usize, usize)>,
    /// A time span to highlight.
    pub highlight: Option<(i64, i64)>,
    /// The OHLC line at the top.
    pub legend: bool,
}

#[derive(Debug, Clone)]
pub struct CandleOpts {
    pub log: bool,
    /// Candles in view and candles hidden on the right (panned back), when no `view`.
    pub span: usize,
    pub back: usize,
    /// Price zoom: 1 = fit, < 1 zooms in around the middle (no `view`).
    pub pzoom: f64,
    pub pshift: f64,
    /// Line instead of candles.
    pub line: bool,
    pub axis: bool,
    /// The eased view of an interactive chart; None fits the last `span` bars.
    pub view: Option<CView>,
}

impl Default for CandleOpts {
    fn default() -> Self {
        Self {
            log: false,
            span: 160,
            back: 0,
            pzoom: 1.0,
            pshift: 0.0,
            line: false,
            axis: true,
            view: None,
        }
    }
}

/// The selection's left and right edges: visible, not loud.
pub const SEL_EDGE: f32 = 0.28;
/// The spacing of the background dots on the candles (px).
pub const DOT_STEP: f32 = 28.0;

/// Room for the price axis on the right and the two rows of the time axis.
pub const AXIS_W: f32 = 62.0;
pub const TIME_H: f32 = 30.0;

/// Where things landed, for the mouse.
#[derive(Debug, Clone, Copy, Default)]
pub struct CandleGeo {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// The whole chart's height (plot, panels and time axis).
    pub full_h: f32,
    pub lo: f64,
    pub hi: f64,
    pub log: bool,
    /// The first item at the left edge (fractional).
    pub fstart: f64,
    pub start: usize,
    pub end: usize,
    pub bw: f32,
    pub n: usize,
}

impl CandleGeo {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
    /// Over the price axis on the right.
    pub fn on_price_axis(&self, x: f32, y: f32) -> bool {
        x > self.x + self.w && y >= self.y && y <= self.y + self.full_h - TIME_H
    }
    /// Over the time axis at the bottom.
    pub fn on_time_axis(&self, x: f32, y: f32) -> bool {
        x >= self.x
            && x <= self.x + self.w
            && y > self.y + self.full_h - TIME_H
            && y <= self.y + self.full_h
    }
    /// The AUTO tag at the foot of the price axis.
    pub fn on_auto(&self, x: f32, y: f32) -> bool {
        x > self.x + self.w && y >= self.y + self.h - 22.0 && y <= self.y + self.h + 2.0
    }
    pub fn price_at(&self, y: f32) -> f64 {
        let u = f64::from((self.y + self.h - y) / self.h);
        if self.log {
            (self.lo.ln() + u * (self.hi.ln() - self.lo.ln())).exp()
        } else {
            self.lo + u * (self.hi - self.lo)
        }
    }
    pub fn y_of(&self, p: f64) -> f32 {
        let u = if self.log {
            (p.max(1e-9).ln() - self.lo.ln()) / (self.hi.ln() - self.lo.ln())
        } else {
            (p - self.lo) / (self.hi - self.lo)
        };
        self.y + self.h - u as f32 * self.h
    }
    /// The bar under x, clamped to the series.
    pub fn bar_at(&self, x: f32) -> Option<usize> {
        if self.bw <= 0.0 || self.n == 0 || x < self.x || x > self.x + self.w {
            return None;
        }
        let i = (self.fstart + f64::from((x - self.x) / self.bw)).floor();
        (i >= 0.0 && (i as usize) < self.n).then_some(i as usize)
    }
    /// The item position under x (fractional, may be past the ends).
    pub fn item_at(&self, x: f32) -> f64 {
        self.fstart + f64::from((x - self.x) / self.bw.max(1e-3))
    }
    pub fn x_of(&self, i: usize) -> f32 {
        self.x + ((i as f64 - self.fstart) as f32 + 0.5) * self.bw
    }
}

pub fn candles(
    snap: Rc<CandleSnap>,
    o: Rc<CandleOpts>,
    geo: Rc<Cell<CandleGeo>>,
) -> impl IntoElement {
    paint(move |b, w, cx| paint_candles(b, w, cx, &snap, &o, &geo)).size_full()
}

fn month_label(t0: i64) -> String {
    zoned(t0).strftime("%b %Y").to_string()
}

/// The two rows under the plot: the fine marks (days, hours) above, the coarse ones
/// (months, years, dates) below, with a faint rule up the plot where a coarse one starts.
fn time_axis(
    w: &mut Window,
    cx: &mut App,
    s: &CandleSnap,
    bars: &[Bar],
    a: usize,
    b: usize,
    xb: &dyn Fn(usize) -> f32,
    bw: f32,
    (x, pw, ty): (f32, f32, f32),
) {
    let intra = s.tf.is_some_and(|t| t.intraday());
    let mins = s.tf.map_or(1440, |t| t.minutes().max(1));
    let mut last_fine = f32::MIN;
    let mut last_coarse = f32::MIN;
    for i in a.max(1)..=b {
        let (p, c) = (bars[i - 1].t, bars[i].t);
        let xx = xb(i);
        if xx < x || xx > x + pw {
            continue;
        }
        let (d0, d1) = (ny_date(p), ny_date(c));
        let (coarse, fine, coarse_txt, fine_txt) = if intra {
            let new_day = d0 != d1;
            let m = minute(c);
            let every = if bw * (60 / mins.min(60)) as f32 > 26.0 {
                60
            } else if bw * (120 / mins.min(120)).max(1) as f32 > 26.0 {
                120
            } else {
                240
            };
            let fine = !new_day && m % every == 0 && minute(p) / every != m / every;
            (new_day, fine, t::day(c), t::hm(c))
        } else if mins >= 10080 || bw < 0.9 {
            (
                d0.year() != d1.year(),
                d0.month() != d1.month() && bw * 21.0 > 30.0,
                d1.year().to_string(),
                d1.strftime("%b").to_string(),
            )
        } else {
            // The first bar of a week: its Monday is after the last bar.
            let monday = d1.saturating_sub(
                jiff::Span::new().days(i64::from(d1.weekday().to_monday_zero_offset())),
            );
            let month = (d0.year(), d0.month()) != (d1.year(), d1.month());
            (month, monday > d0 && bw * 5.0 > 22.0, month_label(c), d1.day().to_string())
        };
        if coarse {
            vline(w, xx, ty + 15.0, ty + 26.0, 1.0, t::c(0.25));
            if xx - last_coarse > 64.0 {
                Label::new(w, coarse_txt, 10.0, t::text_a(0.75), MONO).paint(
                    w,
                    cx,
                    xx + 3.0,
                    ty + 14.0,
                );
                last_coarse = xx;
            }
        }
        if fine || (coarse && intra) {
            if xx - last_fine > 30.0 && !coarse {
                let l = Label::new(w, fine_txt, 9.5, t::text_a(0.5), MONO);
                l.paint(w, cx, xx - l.width() / 2.0, ty + 1.0);
                last_fine = xx;
            }
        }
    }
}

fn paint_candles(
    b: Bounds<Pixels>,
    w: &mut Window,
    cx: &mut App,
    s: &CandleSnap,
    o: &CandleOpts,
    geo: &Cell<CandleGeo>,
) {
    let (x, y, wd, h) = origin(&b);
    let bars = &*s.bars;
    let n = bars.len();
    if n < 2 {
        return;
    }
    let axis = if o.axis { AXIS_W } else { 0.0 };
    let time_h = if o.axis { TIME_H } else { 18.0 };
    let pw = wd - axis;
    let ph = h - time_h;

    // The window over the bars: the eased view, or the last `span` bars.
    let (fstart, fspan, future) = match o.view {
        Some(v) => (v.start, v.span.max(2.0), 0usize),
        None => {
            let span = o.span.clamp(10, n.max(10)).min(n);
            let back = o.back.min(n - span);
            let future = 3;
            ((n - back - span) as f64, (span + future) as f64, future)
        }
    };
    let _ = future;
    let bw = pw / fspan as f32;
    let start = fstart.floor().max(0.0) as usize;
    let end = (((fstart + fspan).ceil()) as usize).min(n).max(start + 1).min(n);
    if start >= n {
        return;
    }
    let vis = &bars[start..end];
    let at_end = end == n;

    let (lo, hi) = match o.view {
        Some(v) => (v.lo, v.hi),
        None => {
            let mut lo = vis.iter().map(|b| b.l).fold(f64::INFINITY, f64::min);
            let mut hi = vis.iter().map(|b| b.h).fold(f64::NEG_INFINITY, f64::max);
            if at_end && s.px > 0.0 {
                lo = lo.min(s.px);
                hi = hi.max(s.px);
            }
            let pad = (hi - lo).max(hi * 0.002) * 0.08;
            lo -= pad;
            hi += pad;
            let mid = (lo + hi) / 2.0 + o.pshift * (hi - lo);
            let half = (hi - lo) / 2.0 * o.pzoom;
            ((mid - half).max(if o.log { hi * 1e-4 } else { f64::MIN }), mid + half)
        }
    };
    let price_h = ph;
    let g = CandleGeo {
        x,
        y,
        w: pw,
        h: price_h,
        full_h: h,
        lo,
        hi,
        log: o.log,
        fstart,
        start,
        end,
        bw,
        n,
    };
    geo.set(g);
    let yp = |p: f64| g.y_of(p);
    let xb = |i: usize| g.x_of(i);
    let ty = y + h - time_h;
    // The percentages are against the close before the session (or the first bar).
    let refp = if s.prev > 0.0 { s.prev } else { bars[n.saturating_sub(2)].c };

    w.with_content_mask(
        Some(ContentMask { bounds: Bounds::new(b.origin, size(px(wd), px(h))) }),
        |w| {
            w.with_content_mask(
                Some(ContentMask { bounds: Bounds::new(b.origin, size(px(pw), px(h))) }),
                |w| {
                    // Extended hours shaded.
                    if s.tf.is_some_and(|t| t.intraday()) {
                        let mut day = Day::of(vis.first().map_or(0, |bar| bar.t));
                        for (j, bar) in vis.iter().enumerate() {
                            day = day.at(bar.t);
                            if !day.regular(bar.t) {
                                rect(w, xb(start + j) - bw / 2.0, y, bw + 0.5, ph, t::c(0.035));
                            }
                        }
                    }
                    // A highlighted span .
                    if let Some((t0, t1)) = s.highlight {
                        let i0 = vis.iter().position(|b| b.t >= t0);
                        let i1 = vis.iter().rposition(|b| b.t <= t1);
                        if let (Some(a), Some(z)) = (i0, i1) {
                            let x0 = xb(start + a) - bw / 2.0;
                            let x1 = x0 + (z - a + 1) as f32 * bw;
                            rect(w, x0, y, x1 - x0, ph, t::c(0.09));
                            vline(w, x0, y, y + ph, 1.0, t::alpha(t::acc_hi(), SEL_EDGE));
                            vline(w, x1, y, y + ph, 1.0, t::alpha(t::acc_hi(), SEL_EDGE));
                        }
                    }
                    // The selection.
                    if let Some((a, z)) = s.selection {
                        let (a, z) = (a.min(z).max(start), a.max(z).min(end.saturating_sub(1)));
                        if a <= z {
                            let x0 = xb(a) - bw / 2.0;
                            let x1 = xb(z) + bw / 2.0;
                            rect(w, x0, y, x1 - x0, ph, t::alpha(t::acc_hi(), 0.08));
                            vline(w, x0, y, y + ph, 1.0, t::alpha(t::acc_hi(), SEL_EDGE));
                            vline(w, x1, y, y + ph, 1.0, t::alpha(t::acc_hi(), SEL_EDGE));
                        }
                    }
                    // The plan's risk and reward.
                    for (a, z, c) in &s.bands {
                        let (y0, y1) = (yp(*a), yp(*z));
                        let (top, bot) = (y0.min(y1).max(y), y0.max(y1).min(y + price_h));
                        if bot > top {
                            rect(w, x, top, pw, bot - top, t::alpha(*c, 0.07));
                        }
                    }
                },
            );

            // The dot grid belongs to the chart (the user, 2026-12-07): a dot at each level of
            // the price axis by every n-th bar (about one per DOT_STEP), so it pans, zooms and
            // rescales with the bars and prices. Then the price axis.
            let step = nice_step(hi - lo, price_h);
            {
                let thin = ((DOT_STEP / bw.max(0.01)).ceil() as usize).max(1);
                let dot = t::c(0.20);
                let mut level = (lo / step).ceil() * step;
                while level <= hi {
                    let gy = yp(level);
                    if gy >= y && gy <= y + price_h {
                        for i in (start..end).filter(|i| i % thin == 0) {
                            let gx = xb(i);
                            if gx >= x && gx <= x + pw {
                                rect(w, gx - 0.75, gy - 0.75, 1.5, 1.5, dot);
                            }
                        }
                    }
                    level += step;
                }
            }
            let mut p = (lo / step).ceil() * step;
            while p <= hi {
                let yy = yp(p);
                if o.axis {
                    hline(w, x + pw, x + pw + 4.0, yy, 1.0, t::c(0.3));
                    Label::new(w, fmt_px(p), 10.5, t::text_a(0.65), MONO).paint(
                        w,
                        cx,
                        x + pw + 8.0,
                        yy - 6.5,
                    );
                    // The same level as a percentage from the reference, on the left.
                    if refp > 0.0 && o.view.is_some() {
                        Label::new(w, t::pct(p / refp - 1.0, 0), 9.0, t::text_a(0.3), MONO).paint(
                            w,
                            cx,
                            x + 4.0,
                            yy - 6.0,
                        );
                    }
                }
                p += step;
            }
            if o.axis {
                time_axis(w, cx, s, bars, start, end - 1, &xb, bw, (x, pw, ty));
            }

            w.with_content_mask(
                Some(ContentMask { bounds: Bounds::new(b.origin, size(px(pw), px(h))) }),
                |w| {
                    // Candles (or a line).
                    if o.line {
                        let pts: Vec<(f32, f32)> =
                            (start..end).map(|i| (xb(i), yp(bars[i].c))).collect();
                        poly(w, &pts, 1.4, t::acc_hi());
                    } else {
                        for (j, bar) in vis.iter().enumerate() {
                            let xx = xb(start + j);
                            let up = bar.c >= bar.o;
                            let c = if up { t::up_c() } else { t::down_c() };
                            if bw < 1.6 {
                                vline(w, xx - 0.5, yp(bar.h), yp(bar.l), 1.0, t::alpha(c, 0.85));
                                continue;
                            }
                            // Solid bodies; the wick only above and below them, never through.
                            let (top, bot) = (yp(bar.o.max(bar.c)), yp(bar.o.min(bar.c)));
                            vline(w, xx - 0.5, yp(bar.h), top, 1.0, c);
                            vline(w, xx - 0.5, bot, yp(bar.l), 1.0, c);
                            let body_w = (bw * 0.62).clamp(1.0, 24.0);
                            rect(w, xx - body_w / 2.0, top, body_w, (bot - top).max(1.0), c);
                        }
                    }

                    // The session open.
                    if s.open > 0.0 && s.tf.is_some_and(|t| t.intraday()) {
                        dashed(w, (x, yp(s.open)), (x + pw, yp(s.open)), 1.0, t::c(0.25));
                    }

                    // The bid and the ask.
                    if let Some((bid, ask)) = s.quote {
                        for (p, c, name, dy) in
                            [(bid, t::up_c(), "bid", 2.0), (ask, t::down_c(), "ask", -13.0)]
                        {
                            let yy = yp(p);
                            if yy > y && yy < y + price_h {
                                hline(w, x, x + pw, yy, 1.0, t::alpha(c, 0.35));
                                let l = Label::new(
                                    w,
                                    format!("{name} {}", fmt_px(p)),
                                    9.0,
                                    t::alpha(c, 0.8),
                                    MONO,
                                );
                                l.paint(w, cx, x + 6.0, yy + dy);
                            }
                        }
                    }

                    // Old-style lines (charts that give no levels).
                    for ln in &s.lines {
                        let yy = yp(ln.price);
                        if yy < y || yy > y + price_h {
                            continue;
                        }
                        let x0 = ln
                            .from
                            .and_then(|f| vis.iter().position(|b| b.t >= f))
                            .map_or(x, |j| xb(start + j));
                        if ln.dashed {
                            dashed(w, (x0, yy), (x + pw, yy), 1.0, t::alpha(ln.color, 0.75));
                        } else {
                            hline(w, x0, x + pw, yy, 1.0, t::alpha(ln.color, 0.75));
                        }
                        tag(
                            w,
                            cx,
                            x0 + 4.0,
                            yy,
                            format!("{} {}", ln.label, fmt_px(ln.price)),
                            t::alpha(t::bg0(), 0.92),
                            ln.color,
                        );
                    }

                    // Fills as small triangles.
                    for f in &s.fills {
                        let Some(j) = vis.iter().rposition(|b| b.t <= f.t) else { continue };
                        if f.t < vis[0].t {
                            continue;
                        }
                        let xx = xb(start + j);
                        let yy = yp(f.price);
                        let c = if f.buy { t::up_c() } else { t::down_c() };
                        if f.buy {
                            polygon(
                                w,
                                &[(xx, yy + 3.0), (xx - 5.0, yy + 11.0), (xx + 5.0, yy + 11.0)],
                                c,
                            );
                        } else {
                            polygon(
                                w,
                                &[(xx, yy - 3.0), (xx - 5.0, yy - 11.0), (xx + 5.0, yy - 11.0)],
                                c,
                            );
                        }
                        if !f.label.is_empty() {
                            Label::new(w, f.label.clone(), 9.5, c, MONO).paint(
                                w,
                                cx,
                                xx + 7.0,
                                if f.buy { yy + 4.0 } else { yy - 16.0 },
                            );
                        }
                    }

                    // Rule lights under the bars.
                    for (lt, c) in &s.lights {
                        if let Some(j) = vis.iter().position(|b| b.t == *lt) {
                            let xx = xb(start + j);
                            rect(w, xx - 2.0, y + price_h - 6.0, 4.0, 4.0, *c);
                        }
                    }

                    // Events: small lettered boxes along the bottom of the plot.
                    for e in &s.events {
                        let Some(j) = vis.iter().rposition(|b| b.t <= e.t) else { continue };
                        if e.t < vis[0].t {
                            continue;
                        }
                        let xx = xb(start + j);
                        let c = e.kind.color();
                        let by = y + ph - 15.0;
                        vline(w, xx, by - 6.0, by, 1.0, t::alpha(c, 0.4));
                        rect(w, xx - 6.0, by, 12.0, 12.0, t::alpha(t::bg0(), 0.9));
                        let l = Label::new(w, e.kind.glyph(), 9.5, c, MONO);
                        l.paint(w, cx, xx - l.width() / 2.0, by);
                    }

                    // The last price across the plot (dashed and light).
                    if at_end && s.px > 0.0 {
                        let ly = yp(s.px);
                        let mut xx = x;
                        while xx < x + pw {
                            hline(w, xx, (xx + 3.0).min(x + pw), ly, 1.0, t::c(0.45));
                            xx += 9.0;
                        }
                    }
                },
            );

            // The highest and lowest bars in view: dotted leaders to tags on the axis.
            if o.axis && o.view.is_some() {
                let (mut hi_i, mut lo_i) = (start, start);
                for i in start..end {
                    if bars[i].h > bars[hi_i].h {
                        hi_i = i;
                    }
                    if bars[i].l < bars[lo_i].l {
                        lo_i = i;
                    }
                }
                for (i, p, name) in [(hi_i, bars[hi_i].h, "H"), (lo_i, bars[lo_i].l, "L")] {
                    let yy = yp(p);
                    if yy < y + 4.0 || yy > y + price_h - 4.0 {
                        continue;
                    }
                    let x0 = xb(i) + bw / 2.0 + 3.0;
                    let mut xx = x0;
                    while xx < x + pw {
                        hline(w, xx, (xx + 2.0).min(x + pw), yy, 1.0, t::c(0.3));
                        xx += 5.0;
                    }
                    let l =
                        Label::new(w, format!("{name} {}", fmt_px(p)), 10.0, t::text_a(0.8), MONO);
                    rect(w, x + pw + 2.0, yy - 8.0, l.width() + 8.0, 16.0, t::bg0());
                    let c = t::c(0.3);
                    hline(w, x + pw + 2.0, x + pw + l.width() + 10.0, yy - 8.0, 1.0, c);
                    hline(w, x + pw + 2.0, x + pw + l.width() + 10.0, yy + 8.0, 1.0, c);
                    l.paint(w, cx, x + pw + 6.0, yy - 6.5);
                }
            }

            // The last price's tag, with the day's change under it.
            let last_y =
                (at_end && s.px > 0.0).then(|| yp(s.px)).filter(|ly| *ly > y && *ly < y + price_h);
            // Levels: positions, orders, the expected move, agents.
            let x_from =
                |f: i64| vis.iter().position(|b| b.t >= f).map(|j| xb(start + j) - bw / 2.0);
            let plot = Plot {
                left: x,
                right: x + pw,
                top: y + if s.legend { 20.0 } else { 0.0 },
                bottom: y + price_h,
                y_of: &yp,
                x_from: &x_from,
            };
            let hits = levels::draw_levels(w, cx, &s.levels, &plot, last_y, s.hover_level);
            if let Some(ly) = last_y
                && o.axis
            {
                let up = s.px >= refp;
                tag(w, cx, x + pw + 2.0, ly, fmt_px(s.px), t::acc(), t::bg0());
                if refp > 0.0 {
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

            // The crosshair: the full one with tags where the pointer is, the price line from
            // the other chart otherwise.
            let mine = s
                .pointer
                .filter(|(px_, py_)| *px_ >= x && *px_ <= x + pw && *py_ >= y && *py_ <= y + ph);
            if let Some((mx, my)) = mine {
                let i = g.bar_at(mx);
                let cxp = i.map_or(mx, |i| xb(i));
                let ch = t::c(0.35);
                levels::cross_v(w, cxp, y, y + ph, ch);
                if my <= y + price_h {
                    levels::cross_h(w, x, x + pw, my, ch);
                    let p = g.price_at(my);
                    if o.axis {
                        tag(w, cx, x + pw + 2.0, my, fmt_px(p), t::bg2(), t::text());
                    }
                    if refp > 0.0 {
                        let l = Label::new(w, t::pct(p / refp - 1.0, 2), 9.5, t::text(), MONO);
                        rect(w, x, my - 8.0, l.width() + 8.0, 16.0, t::bg2());
                        l.paint(w, cx, x + 4.0, my - 6.5);
                    }
                }
                if let Some(i) = i {
                    let txt = if s.tf.is_some_and(|t| t.intraday()) {
                        format!("{} {}", t::day(bars[i].t), t::hm(bars[i].t))
                    } else {
                        t::date(bars[i].t)
                    };
                    levels::boxed(
                        w,
                        cx,
                        txt,
                        cxp,
                        ty + 1.0,
                        0.5,
                        t::bg2(),
                        t::text(),
                        Some(x + pw),
                    );
                }
            } else {
                if let Some(ht) = s.hover_t
                    && let Some(j) = vis.iter().rposition(|b| b.t <= ht)
                {
                    levels::cross_v(w, xb(start + j), y, y + ph, t::alpha(t::acc_hi(), 0.45));
                }
                if let Some(p) = s.hover_price {
                    let hy = yp(p);
                    if hy > y && hy < y + price_h {
                        levels::cross_h(w, x, x + pw, hy, t::c(0.3));
                        if o.axis {
                            tag(w, cx, x + pw + 2.0, hy, fmt_px(p), t::bg1(), t::text());
                        }
                    }
                }
            }

            // The OHLC line of the bar under the pointer (the last one otherwise).
            if s.legend {
                let i = mine.and_then(|(mx, _)| g.bar_at(mx)).unwrap_or(n - 1);
                let bar = &bars[i];
                let prev = if i > 0 { bars[i - 1].c } else { bar.o };
                let c = if bar.c >= bar.o { t::up_c() } else { t::down_c() };
                rect(w, x, y, pw, 19.0, t::alpha(t::bg0(), 0.82));
                let mut lx = x + 6.0;
                for (k, v) in [
                    ("O", fmt_px(bar.o)),
                    ("H", fmt_px(bar.h)),
                    ("L", fmt_px(bar.l)),
                    ("C", fmt_px(bar.c)),
                    ("", t::pct(bar.c / prev - 1.0, 2)),
                    ("V", t::money(bar.v, false).trim_start_matches('$').to_string()),
                ] {
                    if !k.is_empty() {
                        let l = Label::new(w, k, 10.0, t::text_a(0.45), MONO);
                        l.paint(w, cx, lx, y + 4.0);
                        lx += l.width() + 3.0;
                    }
                    let l =
                        Label::new(w, v, 10.0, if k == "V" { t::text_a(0.75) } else { c }, MONO);
                    l.paint(w, cx, lx, y + 4.0);
                    lx += l.width() + 9.0;
                }
            }

            // The selection's numbers.
            if let Some((a, z)) = s.selection {
                let (a, z) = (a.min(z), a.max(z).min(n - 1));
                if z > a {
                    let st = crate::charts::range_stats(bars, a, z);
                    let lines = vec![
                        format!("{} → {}", t::date(st.from), t::date(st.to)),
                        format!("{} bars   {}", st.bars, t::pct(st.change, 2)),
                        format!("High {}   Low {}", fmt_px(st.high), fmt_px(st.low)),
                        format!(
                            "Volume {}   max DD {}",
                            t::money(st.volume, false).trim_start_matches('$'),
                            t::pct(st.max_dd, 1)
                        ),
                    ];
                    levels::panel(
                        w,
                        cx,
                        &lines,
                        (xb(a.max(start)) + xb(z.min(end - 1))) / 2.0,
                        y + 24.0,
                        x,
                        x + pw,
                    );
                }
            }

            // The details of the level tag the pointer rests on.
            if let Some(hl) = s.hover_level
                && let Some(hit) = hits.iter().find(|h| h.idx == hl)
                && let Some(l) = s.levels.get(hl)
            {
                levels::draw_level_detail(w, cx, hit, l, x, y, y + price_h);
            }
            *s.hits.borrow_mut() = hits;

            // AUTO: the prices were set by hand; a click fits them again.
            if o.axis && o.view.is_some_and(|v| v.manual) {
                let l = Label::new(w, "AUTO", 9.5, t::acc_hi(), MONO);
                rect(
                    w,
                    x + pw + 3.0,
                    y + price_h - 19.0,
                    AXIS_W - 6.0,
                    16.0,
                    t::alpha(t::bg2(), 0.95),
                );
                l.paint(w, cx, x + pw + 3.0 + (AXIS_W - 6.0 - l.width()) / 2.0, y + price_h - 17.5);
            }
        },
    );
}
