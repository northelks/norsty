//! The two charts' views and gestures, as the Flutter charts behave
//! (`viewport.dart`, `gestures.dart`, `candle_chart.dart`, `pnf_chart.dart`): a drag pans
//! with inertia and rubber-band edges, a vertical wheel zooms around the item under the
//! pointer and a horizontal one pans, a drag on the price axis stretches the prices (then
//! the AUTO tag fits them again), a drag on the time axis zooms, a double click resets with
//! an eased jump, shift + drag selects, a click on a candle picks it, a click on a level's
//! tag opens its position or order (an arrow tag scrolls the prices to its line), and the
//! tags show their details while the pointer rests on them.

use std::time::Instant;

use gpui::{Context, CursorStyle, Window};
use nt_charts::pnf::PView;
use nt_charts::{CView, Level, LevelStyle, LevelTap};
use nt_data::{Bar, OrderStatus, Side};
use nt_kit::theme as t;

use super::Market;

/// Which chart a gesture is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Candles,
    Pnf,
}

/// What a press of the left button started.
#[derive(Debug, Clone, Copy)]
pub enum Gesture {
    Pan {
        which: Which,
        x0: f32,
        y0: f32,
        lx: f32,
        ly: f32,
        lt: Instant,
        vel: f64,
        moved: bool,
        dy: f32,
    },
    PriceAxis {
        which: Which,
        y: f32,
    },
    TimeAxis {
        which: Which,
        x: f32,
    },
    Select {
        which: Which,
        a: f64,
        l0: f64,
    },
}

/// Pixels of a bar on screen at the first view and after a reset.
const HOME_SLOT: f32 = 7.0;
/// Pixels of a P&F box at the first view.
const HOME_CELL: f32 = 12.0;

fn fmt(v: f64) -> String {
    nt_charts::fmt_px(v)
}
fn signed(v: f64) -> String {
    format!("{}{}", if v >= 0.0 { "+" } else { "−" }, fmt(v.abs()))
}

fn usd(v: f64) -> String {
    format!("{}${:.0}", if v >= 0.0 { "+" } else { "−" }, v.abs())
}

impl Market {
    // ------------------------------------------------------------------ views

    /// Every frame: the counts, the targets of the auto-fitted axes and one tick of the
    /// eased values; asks for another frame while anything moves.
    pub(super) fn sync_views(&mut self, bars: &[Bar], symbol: &str, last_px: f64, w: &mut Window) {
        let n = bars.len();
        let key = (symbol.to_string(), self.tf, self.ext);
        let fresh = key != self.view_key;
        let g = self.geo_c.get();
        let plot_w = if g.w > 10.0 { g.w } else { 900.0 };
        // Candles.
        self.cv.min_span = 10f64.min(n as f64).max(2.0);
        self.cv.max_span = (n as f64 * 1.15).max(40.0);
        self.cv.right_pad = 4.0;
        // The first view, and again when the chart first gets its real width.
        // Also when the width changes while the view is still the home one (the first
        // layouts can be narrower than the settled one).
        let at_home = self.fit_c > 10.0
            && (self.cv.span - f64::from(self.fit_c / HOME_SLOT)).abs() < 0.5
            && self.cv.is_at_end();
        let sized = g.w > 10.0 && (self.fit_c - g.w).abs() > 0.5 && (self.fit_c < 10.0 || at_home);
        if fresh || self.cv.count() == 0 || sized {
            if g.w > 10.0 {
                self.fit_c = g.w;
            }
            self.cv.span = f64::from(plot_w / HOME_SLOT);
            self.cv.set_count(n, true);
            self.c_auto = true;
            self.selection = None;
        } else if self.cv.count() != n {
            self.cv.set_count(n, false);
        }
        if let Some((a, b)) = self.cv.visible() {
            let a = a.min(n.saturating_sub(1));
            let b = b.min(n.saturating_sub(1));
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for bar in &bars[a..=b] {
                lo = lo.min(bar.l);
                hi = hi.max(bar.h);
            }
            if b + 1 == n && last_px > 0.0 {
                lo = lo.min(last_px);
                hi = hi.max(last_px);
            }
            if lo.is_finite() && self.c_auto {
                let log = self.copts.log;
                let (u0, u1) = if log { (lo.max(1e-9).ln(), hi.max(1e-9).ln()) } else { (lo, hi) };
                let pad = ((u1 - u0) * 0.08).max(u1.abs() * 1e-4 + 1e-9);
                let (t0, t1) = (u0 - pad, u1 + pad);
                let (t0, t1) = if log { (t0.exp(), t1.exp()) } else { (t0, t1) };
                self.cy.target(t0, t1, fresh || !self.cy.is_set());
            }
        }
        // P&F columns.
        let (cols, fit) = {
            let b = self.built.borrow();
            match b.as_ref() {
                Some(bt) => (bt.chart.columns.len(), Some(self.pnf_fit(bt))),
                None => (0, None),
            }
        };
        let pkey = (
            self.popts.box_size.to_bits(),
            self.popts.reversal,
            self.popts.method,
            self.popts.scale,
            self.popts.auto_box,
        );
        let pfresh = fresh || pkey != self.pview_key || self.pv.count() == 0;
        if cols > 0 {
            let gp = self.geo_p.get();
            let pw = if gp.w > 10.0 { gp.w } else { 600.0 };
            self.pv.min_span = f64::from((pw / 60.0).max(4.0));
            self.pv.max_span = (cols as f64 + 20.0).max(self.pv.min_span + 1.0);
            self.pv.right_pad = 2.0;
            // Fit again when the plot is resized while the view follows the latest columns.
            let resized = gp.w > 10.0
                && ((self.fit_p.0 - gp.w).abs() > 0.5 || (self.fit_p.1 - gp.h).abs() > 0.5);
            if pfresh || (resized && self.p_auto && self.pv.is_at_end()) {
                if gp.w > 10.0 {
                    self.fit_p = (gp.w, gp.h);
                }
                self.pv.span = fit.map_or(f64::from(pw / HOME_CELL), |(span, _)| span);
                self.pv.set_count(cols, true);
                self.p_auto = true;
                self.pview_key = pkey;
                if let Some((_, mid)) = fit {
                    self.py.target(mid, true);
                }
            } else if self.pv.count() != cols {
                self.pv.set_count(cols, false);
            }
            if self.p_auto {
                let target = self.pnf_center();
                if let Some(tg) = target {
                    self.py.target(tg, pfresh || !self.py.is_set());
                }
            }
        }
        // A symbol with no columns yet (its bars still loading) forgets the last one's view,
        // so its own columns get a fresh one when they come (2026-12-01: a view left from a
        // longer chart pointed past them and the P&F crashed).
        if cols == 0 {
            self.pv.set_count(0, true);
        }
        if n == 0 {
            self.cv.set_count(0, true);
        }
        self.view_key = key;

        // One tick of everything that eases.
        let now = Instant::now();
        let dt = self
            .last_tick
            .map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f64())
            .clamp(0.0, 0.05);
        self.last_tick = Some(now);
        let mut moving = self.cv.tick(dt);
        moving |= self.cy.tick(dt);
        moving |= self.pv.tick(dt);
        moving |= self.py.tick(dt);
        if moving {
            w.request_animation_frame();
        } else {
            self.last_tick = None;
        }
        self.copts.view = Some(CView {
            start: self.cv.start,
            span: self.cv.span,
            lo: self.cy.lo,
            hi: self.cy.hi,
            manual: !self.c_auto,
        });
        self.popts.view = (cols > 0).then(|| PView {
            start: self.pv.start,
            span: self.pv.span,
            yc: self.py.v,
            manual: !self.p_auto,
        });
    }

    /// The span that fits the latest columns' range to the plot's height with boxes near
    /// the home size, and the middle level (`_fit`).
    fn pnf_fit(&self, bt: &nt_charts::pnf::Built) -> (f64, f64) {
        let cols = &bt.chart.columns;
        if cols.is_empty() {
            return (60.0, 0.0);
        }
        let g = self.geo_p.get();
        let (pw, ph) = if g.w > 10.0 { (g.w, g.h) } else { (600.0, 400.0) };
        let mut c = HOME_CELL;
        for _ in 0..6 {
            let a = (cols.len() as f32 + 2.0 - pw / c).floor().clamp(0.0, cols.len() as f32 - 1.0)
                as usize;
            let lo = cols[a..].iter().map(|x| x.lo).min().unwrap_or(0);
            let hi = cols[a..].iter().map(|x| x.hi).max().unwrap_or(0);
            if (hi - lo + 4) as f32 * c <= ph {
                break;
            }
            c = (HOME_CELL * 0.45).max(ph / (hi - lo + 4) as f32);
        }
        let lo = cols.iter().rev().take((pw / c) as usize).map(|x| x.lo).min().unwrap_or(0);
        let hi = cols.iter().rev().take((pw / c) as usize).map(|x| x.hi).max().unwrap_or(0);
        (f64::from(pw / c), (lo + hi) as f64 / 2.0)
    }

    /// Where the P&F view's middle should be (`_retarget`): the middle of the columns in
    /// view when they fit; at the live edge the end of the latest column; in the past the
    /// median of the columns' middles.
    fn pnf_center(&self) -> Option<f64> {
        let b = self.built.borrow();
        let bt = b.as_ref()?;
        let cols = &bt.chart.columns;
        let (a, z) = self.pv.visible()?;
        let z = z.min(cols.len() - 1);
        let lo = cols[a..=z].iter().map(|c| c.lo).min()? as f64;
        let hi = cols[a..=z].iter().map(|c| c.hi).max()? as f64;
        let g = self.geo_p.get();
        let ph = if g.h > 10.0 { g.h } else { 400.0 };
        let cell = (if g.w > 10.0 { g.w } else { 600.0 } / self.pv.span.max(1.0) as f32).max(1.0);
        let rows = f64::from(ph / cell);
        let mid = (lo + hi) / 2.0;
        Some(if hi - lo + 3.0 <= rows || hi - lo <= rows * 0.8 {
            mid
        } else if self.pv.is_at_end() {
            let anchor = if cols[z].is_x() { cols[z].hi } else { cols[z].lo } as f64;
            anchor.clamp(lo + rows * 0.4, hi - rows * 0.4)
        } else {
            let step = ((z - a + 1) / 200).max(1);
            let mut mids: Vec<f64> =
                (a..=z).step_by(step).map(|i| (cols[i].lo + cols[i].hi) as f64 / 2.0).collect();
            mids.sort_by(f64::total_cmp);
            mids[mids.len() / 2].clamp(lo + rows * 0.4, hi - rows * 0.4)
        })
    }

    /// Back to the first view of both charts, eased.
    pub fn reset_views(&mut self) {
        self.c_auto = true;
        let g = self.geo_c.get();
        let span = f64::from(if g.w > 10.0 { g.w } else { 900.0 } / HOME_SLOT);
        self.cv.left_room = 0.0;
        self.cv.right_room = 0.0;
        self.cv.animate_to(None, Some(span), 0.35);
        self.p_auto = true;
        let fit = self.built.borrow().as_ref().map(|bt| self.pnf_fit(bt));
        if let Some((span, _)) = fit {
            self.pv.animate_to(None, Some(span), 0.35);
        }
    }

    // ------------------------------------------------------------------ levels

    /// The lines of the open symbol's positions and working orders (restored 2026-12-09 from
    /// the trader's desk of 2026-11-26): a position is its entry with the P&L, and its stop
    /// and target with their distance from the price now in points, per cent and money; a
    /// working order is its line with its loss and profit legs. More than three orders on the
    /// symbol fold into one line per side. A click on a tag opens the position or the order.
    pub(super) fn chart_levels(
        &self,
        cx: &gpui::App,
        last: f64,
    ) -> (Vec<Level>, Vec<(f64, f64, gpui::Hsla)>) {
        let h = self.hub(cx);
        let w = &h.world;
        let s = &h.symbol;
        let broker = if w.demo { "demo broker" } else { "Alpaca paper" };
        let mut out = Vec::new();
        for p in w.positions.iter().filter(|p| &p.s == s) {
            let short = p.qty < 0;
            let sign = if short { -1.0 } else { 1.0 };
            let q = p.qty.unsigned_abs() as f64;
            let now = if last > 0.0 { last } else { p.avg };
            let pl = (now - p.avg) * q * sign;
            let plp = if p.avg > 0.0 { (now / p.avg - 1.0) * sign } else { 0.0 };
            let stop = (p.stop > 0.0).then_some(p.stop);
            let target = (p.target > 0.0).then_some(p.target);
            let mut detail = vec![
                format!("{} {} {} · {broker}", p.s, if short { "short" } else { "long" }, q),
                format!("open {}   now {}", fmt(p.avg), fmt(now)),
                format!("P&L {} · {}", usd(pl), t::pct(plp, 2)),
                stop.map_or("no stop".into(), |v| {
                    format!("stop {} · {}", fmt(v), usd((v - now) * q * sign))
                }),
                target.map_or("no target".into(), |v| {
                    format!("target {} · {}", fmt(v), usd((v - now) * q * sign))
                }),
            ];
            if !p.by.is_empty() {
                detail.push(format!("opened by {} · {}", p.by, t::ago(p.opened)));
            }
            if !p.strategy.is_empty() {
                detail.push(format!("program {}", p.strategy));
            }
            detail.push("click: the position's window".into());
            let tap = LevelTap::Position(p.s.clone());
            let mut l = Level::new(
                p.avg,
                format!(
                    "open {} {} @ {} · {} · {}",
                    if short { "short" } else { "long" },
                    q,
                    fmt(p.avg),
                    usd(pl),
                    t::pct(plp, 2)
                ),
                if pl >= 0.0 { t::up_c() } else { t::down_c() },
            )
            .style(LevelStyle::Solid)
            .detail(detail.clone())
            .tap(tap.clone());
            l.from = Some(p.opened);
            out.push(l);
            for (k, v, colour) in [("stop", stop, t::down_c()), ("target", target, t::up_c())] {
                let Some(v) = v else { continue };
                let d = v - now;
                let mut l = Level::new(
                    v,
                    format!(
                        "{k} {} · {} · {} · {}",
                        fmt(v),
                        signed(d),
                        t::pct(d / now.max(1e-9), 2),
                        usd(d * q * sign)
                    ),
                    colour,
                )
                .style(LevelStyle::Solid)
                .detail(detail.clone())
                .tap(tap.clone());
                l.from = Some(p.opened);
                out.push(l);
            }
        }
        let working: Vec<&nt_data::Order> = w
            .orders
            .iter()
            .filter(|o| &o.s == s && o.status == OrderStatus::Working && o.px > 0.0 && !w.is_leg(o))
            .collect();
        let line = |o: &nt_data::Order| {
            let d = if last > 0.0 { o.px - last } else { 0.0 };
            format!(
                "{} {} {} @ {} · {} · {}",
                if o.side == Side::Buy { "buy" } else { "sell" },
                o.kind.label().to_lowercase(),
                o.qty,
                fmt(o.px),
                signed(d),
                t::pct(d / last.max(1e-9), 2)
            )
        };
        if working.len() <= 3 {
            for o in working {
                let buy = o.side == Side::Buy;
                let sign = if buy { 1.0 } else { -1.0 };
                let q = o.qty as f64;
                let detail = vec![
                    line(o),
                    format!("{} · {broker} · working", o.s),
                    o.stop.map_or("no loss leg".into(), |v| {
                        format!("loss {} · {}", fmt(v), usd((v - o.px) * q * sign))
                    }),
                    o.target.map_or("no profit leg".into(), |v| {
                        format!("profit {} · {}", fmt(v), usd((v - o.px) * q * sign))
                    }),
                    format!("by {} · {}", o.by, t::ago(o.placed)),
                    "click: the order's window".into(),
                ];
                let tap = LevelTap::Order(o.id.clone());
                out.push(
                    Level::new(o.px, line(o), t::text_a(0.9))
                        .style(LevelStyle::Dashed)
                        .detail(detail.clone())
                        .tap(tap.clone()),
                );
                for (k, v) in [("loss", o.stop), ("profit", o.target)] {
                    let Some(v) = v else { continue };
                    if o.kind == nt_data::OrderKind::Stop && k == "loss" {
                        // A stop order's own price is its stop: no second line.
                        continue;
                    }
                    let dd = v - o.px;
                    out.push(
                        Level::new(
                            v,
                            format!(
                                "{k} {} · {} · {} · {}",
                                fmt(v),
                                signed(dd),
                                t::pct(dd / o.px, 2),
                                usd(dd * q * sign)
                            ),
                            if k == "loss" { t::down_c() } else { t::up_c() },
                        )
                        .style(LevelStyle::Thin)
                        .detail(detail.clone())
                        .tap(tap.clone()),
                    );
                }
            }
        } else {
            for side in [Side::Buy, Side::Sell] {
                let mine: Vec<&&nt_data::Order> =
                    working.iter().filter(|o| o.side == side).collect();
                if mine.is_empty() {
                    continue;
                }
                let lo = mine.iter().map(|o| o.px).fold(f64::MAX, f64::min);
                let hi = mine.iter().map(|o| o.px).fold(f64::MIN, f64::max);
                let nearest = mine
                    .iter()
                    .min_by(|a, b| (a.px - last).abs().total_cmp(&(b.px - last).abs()))
                    .copied();
                let qty: i64 = mine.iter().map(|o| o.qty).sum();
                let mut l = Level::new(
                    nearest.map_or(lo, |o| o.px),
                    format!(
                        "{} {} orders · {qty} · {}–{}",
                        mine.len(),
                        if side == Side::Buy { "buy" } else { "sell" },
                        fmt(lo),
                        fmt(hi)
                    ),
                    t::text_a(0.9),
                )
                .style(LevelStyle::Dashed)
                .detail(mine.iter().map(|o| line(o)).collect());
                if let Some(o) = nearest {
                    l = l.tap(LevelTap::Order(o.id.clone()));
                }
                out.push(l);
            }
        }
        (out, Vec::new())
    }

    /// A click on a level's tag opens its position or order; a click on its arrow scrolls
    /// the prices to its line.
    pub(super) fn level_tap(
        &mut self,
        which: Which,
        idx: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hits = if which == Which::Candles {
            self.hits_c.borrow().clone()
        } else {
            self.hits_p.borrow().clone()
        };
        let Some(hit) = hits.iter().find(|h| h.idx == idx).copied() else { return };
        let Some(l) = self.levels_now.get(idx).cloned() else { return };
        if hit.off != 0 {
            // An arrow: scroll the prices to show its line.
            self.scroll_to_price(which, l.price);
            cx.notify();
            return;
        }
        match l.tap {
            LevelTap::Position(s) => crate::shell::open_detail(cx, "position", &s, w),
            LevelTap::Order(id) => crate::shell::open_detail(cx, "order", &id, w),
            LevelTap::Move | LevelTap::Advice(_) | LevelTap::None => {}
        }
    }

    fn scroll_to_price(&mut self, which: Which, price: f64) {
        match which {
            Which::Candles => {
                let (lo, hi) = (self.cy.lo, self.cy.hi);
                let span = hi - lo;
                self.c_auto = false;
                if price > hi {
                    self.cy.target(price + span * 0.2 - span, price + span * 0.2, false);
                } else if price < lo {
                    self.cy.target(price - span * 0.2, price - span * 0.2 + span, false);
                }
            }
            Which::Pnf => {
                let lv = self.built.borrow().as_ref().map(|b| b.chart.scale.level(price));
                if let Some(lv) = lv {
                    self.p_auto = false;
                    self.py.target(lv, false);
                }
            }
        }
    }

    // ------------------------------------------------------------------ pointer

    /// The tag under the pointer on a chart.
    pub(super) fn level_at(&self, which: Which, x: f32, y: f32) -> Option<usize> {
        let hits =
            if which == Which::Candles { self.hits_c.borrow() } else { self.hits_p.borrow() };
        hits.iter().find(|h| h.contains(x, y)).map(|h| h.idx)
    }

    pub(super) fn cursor_for(&self, which: Which, x: f32, y: f32) -> CursorStyle {
        if self.level_at(which, x, y).is_some() {
            return CursorStyle::PointingHand;
        }
        let (pa, ta) = match which {
            Which::Candles => {
                let g = self.geo_c.get();
                if !self.c_auto && g.on_auto(x, y) {
                    return CursorStyle::PointingHand;
                }
                (g.on_price_axis(x, y), g.on_time_axis(x, y))
            }
            Which::Pnf => {
                let g = self.geo_p.get();
                (g.on_price_axis(x, y), g.on_time_axis(x, y))
            }
        };
        if pa {
            CursorStyle::ResizeUpDown
        } else if ta {
            CursorStyle::ResizeLeftRight
        } else {
            CursorStyle::Crosshair
        }
    }

    /// The left button went down on a chart.
    pub(super) fn press(
        &mut self,
        which: Which,
        x: f32,
        y: f32,
        clicks: usize,
        shift: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if clicks == 2 {
            if which == Which::Pnf {
                // A double click opens the column (the view resets with 0 or the menu).
                let g = self.geo_p.get();
                if let Some(c) = g.col_at(x) {
                    self.picked_col = Some(c);
                    self.column = Some(super::ColumnInfo { col: c });
                    cx.notify();
                    return;
                }
            }
            self.reset_views();
            cx.notify();
            return;
        }
        if let Some(i) = self.level_at(which, x, y) {
            self.level_tap(which, i, w, cx);
            return;
        }
        match which {
            Which::Candles => {
                let g = self.geo_c.get();
                if !self.c_auto && g.on_auto(x, y) {
                    self.c_auto = true;
                    cx.notify();
                    return;
                }
                if g.on_price_axis(x, y) {
                    self.gesture = Some(Gesture::PriceAxis { which, y });
                    return;
                }
                if g.on_time_axis(x, y) {
                    self.gesture = Some(Gesture::TimeAxis { which, x });
                    return;
                }
                if shift || self.selecting {
                    let a = g.item_at(x);
                    self.clear_picks();
                    self.gesture = Some(Gesture::Select { which, a, l0: 0.0 });
                    return;
                }
            }
            Which::Pnf => {
                let g = self.geo_p.get();
                if !self.p_auto && x > g.x + g.w && y >= g.y + g.h - 22.0 && y <= g.y + g.h {
                    self.p_auto = true;
                    cx.notify();
                    return;
                }
                if g.on_price_axis(x, y) {
                    self.gesture = Some(Gesture::PriceAxis { which, y });
                    return;
                }
                if g.on_time_axis(x, y) {
                    self.gesture = Some(Gesture::TimeAxis { which, x });
                    return;
                }
                if shift {
                    self.clear_picks();
                    self.gesture =
                        Some(Gesture::Select { which, a: g.item_at(x), l0: g.level_f(y) });
                    return;
                }
            }
        }
        match which {
            Which::Candles => self.cv.drag_start(),
            Which::Pnf => self.pv.drag_start(),
        }
        self.gesture = Some(Gesture::Pan {
            which,
            x0: x,
            y0: y,
            lx: x,
            ly: y,
            lt: Instant::now(),
            vel: 0.0,
            moved: false,
            dy: 0.0,
        });
    }

    /// The pointer moved over a chart (with the button down or not).
    pub(super) fn moved(
        &mut self,
        which: Which,
        x: f32,
        y: f32,
        pressed: bool,
        cx: &mut Context<Self>,
    ) {
        let hl = self.level_at(which, x, y);
        match which {
            Which::Candles => {
                self.ptr_c = Some((x, y));
                self.ptr_p = None;
                self.hl_c = hl;
                let g = self.geo_c.get();
                self.hover_price = g.contains(x, y).then(|| g.price_at(y));
                self.hover_t = g
                    .bar_at(x)
                    .filter(|_| x <= g.x + g.w)
                    .and_then(|i| self.bars.get(i))
                    .map(|b| b.t);
            }
            Which::Pnf => {
                self.ptr_p = Some((x, y));
                self.ptr_c = None;
                self.hl_p = hl;
                let g = self.geo_p.get();
                self.hover_price = g.contains(x, y).then(|| g.price_at(y));
                self.hover_t = None;
            }
        }
        self.cursor = self.cursor_for(which, x, y);
        if !pressed {
            if matches!(self.gesture, Some(Gesture::Pan { .. })) {
                self.release(cx);
            }
            cx.notify();
            return;
        }
        let Some(gs) = self.gesture else {
            cx.notify();
            return;
        };
        match gs {
            Gesture::Pan { which, x0, y0, lx, ly, lt, vel, moved, dy } => {
                let (ddx, ddy) = (x - lx, y - ly);
                let moved = moved || (x - x0).abs() + (y - y0).abs() > 3.0;
                let now = Instant::now();
                let dt = now.duration_since(lt).as_secs_f64().max(1e-3);
                let (per, acc_dy) = match which {
                    Which::Candles => {
                        let g = self.geo_c.get();
                        let per = f64::from(g.bw.max(0.05));
                        self.cv.drag_by(f64::from(ddx) / per);
                        if !self.c_auto {
                            let k = f64::from(ddy) / f64::from(g.h.max(1.0))
                                * (self.cy.hi - self.cy.lo);
                            self.cy.target(self.cy.lo + k, self.cy.hi + k, true);
                        }
                        (per, 0.0)
                    }
                    Which::Pnf => {
                        let g = self.geo_p.get();
                        let per = f64::from(g.cell.max(0.5));
                        self.pv.drag_by(f64::from(ddx) / per);
                        let acc = dy + ddy.abs();
                        if acc > 14.0 {
                            self.p_auto = false;
                            let v = self.py.v + f64::from(ddy) / per;
                            self.py.target(v, true);
                        }
                        (per, acc)
                    }
                };
                // Velocity in items per second, smoothed over the last moves.
                let v_now = f64::from(ddx) / per / dt;
                let vel = vel * 0.6 + v_now * 0.4;
                if moved {
                    self.picked_col = None;
                    self.column = None;
                }
                self.gesture = Some(Gesture::Pan {
                    which,
                    x0,
                    y0,
                    lx: x,
                    ly: y,
                    lt: now,
                    vel,
                    moved,
                    dy: acc_dy,
                });
            }
            Gesture::PriceAxis { which, y: y0 } => {
                let d = f64::from(y - y0);
                match which {
                    Which::Candles => {
                        self.c_auto = false;
                        let mid = (self.cy.lo + self.cy.hi) / 2.0;
                        let half = (self.cy.hi - self.cy.lo) / 2.0 * (d * 0.008).exp();
                        self.cy.target(mid - half, mid + half, true);
                    }
                    Which::Pnf => {
                        // Boxes stay square: the price axis zooms the columns.
                        let at_end = self.pv.is_at_end();
                        self.pv.zoom_at((d * 0.006).exp(), if at_end { 1.0 } else { 0.5 });
                    }
                }
                self.gesture = Some(Gesture::PriceAxis { which, y });
            }
            Gesture::TimeAxis { which, x: x0 } => {
                let f = (f64::from(-(x - x0)) * 0.006).exp();
                let v = if which == Which::Candles { &mut self.cv } else { &mut self.pv };
                let anchor = if v.is_at_end() { 1.0 } else { 0.5 };
                v.zoom_at(f, anchor);
                self.gesture = Some(Gesture::TimeAxis { which, x });
            }
            Gesture::Select { which, a, l0 } => match which {
                Which::Candles => {
                    let g = self.geo_c.get();
                    let n = self.bars.len();
                    let i0 = (a.floor().max(0.0) as usize).min(n.saturating_sub(1));
                    let i1 = (g.item_at(x).floor().max(0.0) as usize).min(n.saturating_sub(1));
                    self.selection = Some((i0.min(i1), i0.max(i1)));
                    self.picked_col = None;
                    self.cols_sel = None;
                }
                Which::Pnf => {
                    let g = self.geo_p.get();
                    let cols = self.pv.count();
                    let c0 = (a.floor().max(0.0) as usize).min(cols.saturating_sub(1));
                    let c1 = (g.item_at(x).floor().max(0.0) as usize).min(cols.saturating_sub(1));
                    let _ = l0;
                    self.cols_sel = Some((c0.min(c1), c0.max(c1)));
                    // The bars under those columns light on the candles.
                    let span = {
                        let b = self.built.borrow();
                        b.as_ref().and_then(|bt| {
                            Some((
                                bt.chart.columns.get(c0.min(c1))?.i0,
                                bt.chart.columns.get(c0.max(c1))?.i1,
                            ))
                        })
                    };
                    self.selection = span;
                }
            },
        }
        cx.notify();
    }

    /// A shift selection starts: a picked candle or column and the last selection go, on
    /// both charts.
    fn clear_picks(&mut self) {
        self.picked_col = None;
        self.column = None;
        self.selection = None;
        self.cols_sel = None;
    }

    /// The left button went up: a pan ends with its fling, a click without a move picks.
    pub(super) fn release(&mut self, cx: &mut Context<Self>) {
        let Some(gs) = self.gesture.take() else { return };
        if let Gesture::Pan { which, x0, y0, vel, moved, lt, .. } = gs {
            // A pause before letting go stops the fling.
            let vel = if lt.elapsed().as_millis() > 80 { 0.0 } else { vel };
            match which {
                Which::Candles => self.cv.drag_end(if moved { vel } else { 0.0 }),
                Which::Pnf => self.pv.drag_end(if moved { vel } else { 0.0 }),
            }
            if !moved {
                self.click(which, x0, y0, cx);
            }
        }
        cx.notify();
    }

    /// A plain click on a chart: a candle picks (and lets go of) its bar, a box its
    /// column; anywhere else drops the pick.
    fn click(&mut self, which: Which, x: f32, y: f32, cx: &mut Context<Self>) {
        match which {
            Which::Candles => {
                let g = self.geo_c.get();
                // A news mark under the bars opens the news of that day.
                if y > g.y + g.h - 16.0
                    && y <= g.y + g.h + 4.0
                    && let Some(i) = g.bar_at(x)
                    && let Some(bar) = self.bars.get(i)
                {
                    // The geometry is of the last paint: right after a symbol switch it can
                    // still hold the old symbol's bars, so every index is checked.
                    let t0 = bar.t;
                    let t1 = self.bars.get(i + 1).map_or(t0 + self.tf.minutes() * 60, |b| b.t);
                    if self.open_news_at(t0, t1, cx) {
                        return;
                    }
                }
                self.cols_sel = None;
                let on = bar_under(&self.bars, g.bar_at(x), |b| {
                    y >= g.y_of(b.h) - 6.0 && y <= g.y_of(b.l) + 6.0
                });
                match on {
                    Some(i) if self.selection == Some((i, i)) => self.selection = None,
                    Some(i) => {
                        self.selection = Some((i, i));
                        self.picked_col = None;
                    }
                    None => {
                        self.selection = None;
                        self.picked_col = None;
                        self.column = None;
                    }
                }
            }
            Which::Pnf => {
                let g = self.geo_p.get();
                let col = g.col_at(x);
                // A news mark under a column opens the news of its bars.
                if y > g.y + g.h - 12.0
                    && y <= g.y + g.h + 2.0
                    && let Some(c) = col
                {
                    let span = self.built.borrow().as_ref().and_then(|b| {
                        let cc = b.chart.columns.get(c)?;
                        Some((self.bars.get(cc.i0)?.t, self.bars.get(cc.i1)?.t + 86_400))
                    });
                    if let Some((t0, t1)) = span
                        && self.open_news_at(t0, t1, cx)
                    {
                        return;
                    }
                }
                let lv = g.level_f(y).round() as i64;
                let in_box = col.is_some_and(|c| {
                    self.built.borrow().as_ref().is_some_and(|b| {
                        b.chart.columns.get(c).is_some_and(|cc| lv >= cc.lo && lv <= cc.hi)
                    })
                });
                self.cols_sel = None;
                if in_box && self.picked_col != col {
                    self.picked_col = col;
                    self.column = col.map(|c| super::ColumnInfo { col: c });
                    self.selection = None;
                } else {
                    self.picked_col = None;
                    self.column = None;
                    self.selection = None;
                }
            }
        }
        let _ = cx;
    }

    /// The wheel or the trackpad: vertical zooms around the item under the pointer,
    /// horizontal pans.
    pub(super) fn wheel(&mut self, which: Which, dx: f32, dy: f32, x: f32) {
        let (v, left, width, per) = match which {
            Which::Candles => {
                let g = self.geo_c.get();
                (&mut self.cv, g.x, g.w, g.bw)
            }
            Which::Pnf => {
                let g = self.geo_p.get();
                (&mut self.pv, g.x, g.w, g.cell)
            }
        };
        if dy.abs() > dx.abs() {
            let anchor = f64::from(((x - left) / width.max(1.0)).clamp(0.0, 1.0));
            v.zoom_at((f64::from(-dy) * 0.0025).exp(), anchor);
        } else if per > 0.0 {
            v.drag_start();
            v.drag_by(f64::from(dx) / f64::from(per));
            v.drag_end(0.0);
        }
    }

    /// Keys: pan by a quarter of the view, zoom at the right edge (or the middle).
    pub(super) fn key_pan(&mut self, d: f64) {
        for v in [&mut self.cv, &mut self.pv] {
            let to = v.start + d * v.span * 0.25;
            v.animate_to(Some(to), None, 0.25);
        }
    }

    pub(super) fn key_zoom(&mut self, f: f64) {
        for v in [&mut self.cv, &mut self.pv] {
            let anchor = if v.is_at_end() { 1.0 } else { 0.5 };
            let at = v.start + v.span * anchor;
            let span = (v.span * f).clamp(v.min_span, v.max_span);
            v.animate_to(Some(at - span * anchor), Some(span), 0.2);
        }
    }
}

/// The bar a click at the geometry's index `at` hits, if that index is one of `bars` and
/// `hit` says the pointer is on it. The geometry is of the last paint, so right after a
/// symbol switch `at` can point past the new symbol's bars (a crash on 2026-12-01).
fn bar_under(
    bars: &[nt_data::models::Bar],
    at: Option<usize>,
    hit: impl Fn(&nt_data::models::Bar) -> bool,
) -> Option<usize> {
    at.filter(|&i| bars.get(i).is_some_and(&hit))
}

#[cfg(test)]
mod tests {
    use super::bar_under;

    #[test]
    fn an_index_from_the_old_symbol_hits_nothing() {
        let bars = vec![nt_data::models::Bar::default()];
        assert_eq!(bar_under(&bars, Some(125), |_| true), None);
        assert_eq!(bar_under(&bars, Some(0), |_| true), Some(0));
        assert_eq!(bar_under(&bars, Some(0), |_| false), None);
    }
}
