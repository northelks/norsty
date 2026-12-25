//! The candles' view and gestures: a drag pans with inertia and rubber-band edges, a
//! vertical wheel zooms around the bar under the pointer and a horizontal one pans, a drag
//! on the price axis stretches the prices (then the AUTO tag fits them again), a drag on the
//! time axis zooms, a double click resets with an eased jump, shift + drag selects, a click
//! on a candle picks it, a click on a level's tag opens its position or order (an arrow tag
//! scrolls the prices to its line), and the tags show their details under the pointer.

use std::time::Instant;

use crate::data::{Bar, OrderStatus, Side};
use gpui::{Context, CursorStyle, Window};
use norsty_ui::charts::{CView, Level, LevelStyle, LevelTap};
use norsty_ui::theme as t;

use super::Market;

/// What a press of the left button started.
#[derive(Debug, Clone, Copy)]
pub enum Gesture {
    Pan { x0: f32, y0: f32, lx: f32, ly: f32, lt: Instant, vel: f64, moved: bool },
    PriceAxis { y: f32 },
    TimeAxis { x: f32 },
    Select { a: f64 },
}

/// Pixels of a bar on screen at the first view and after a reset.
const HOME_SLOT: f32 = 7.0;

fn fmt(v: f64) -> String {
    norsty_ui::format::fmt_px(v)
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
    }

    /// Back to the first view, eased.
    pub fn reset_views(&mut self) {
        self.c_auto = true;
        let g = self.geo_c.get();
        let span = f64::from(if g.w > 10.0 { g.w } else { 900.0 } / HOME_SLOT);
        self.cv.left_room = 0.0;
        self.cv.right_room = 0.0;
        self.cv.animate_to(None, Some(span), 0.35);
    }

    // ------------------------------------------------------------------ levels

    /// The lines of the open symbol's positions and working orders (restored 2026-12-09 from
    /// the trader's desk of 2026-11-26): a position is its entry with the P&L, and its stop
    /// and target with their distance from the price now in points, per cent and money; a
    /// working order is its line with its loss and profit legs. More than three orders on the
    /// symbol fold into one line per side. A click on a tag opens the position or the order.
    pub(super) fn chart_levels(&self, cx: &gpui::App, last: f64) -> Vec<Level> {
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
                detail.push(format!(
                    "opened by {} · {}",
                    p.by,
                    p.opened.map_or("—".into(), t::ago)
                ));
            }
            if !p.strategy.is_empty() {
                detail.push(format!("strategy {}", p.strategy));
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
            l.from = p.opened;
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
                l.from = p.opened;
                out.push(l);
            }
        }
        let working: Vec<&crate::data::Order> = w
            .orders
            .iter()
            .filter(|o| &o.s == s && o.status == OrderStatus::Working && o.px > 0.0 && !w.is_leg(o))
            .collect();
        let line = |o: &crate::data::Order| {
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
                    if o.kind == crate::data::OrderKind::Stop && k == "loss" {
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
                let mine: Vec<&&crate::data::Order> =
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
        out
    }

    /// A click on a level's tag opens its position or order; a click on its arrow scrolls
    /// the prices to its line.
    pub(super) fn level_tap(&mut self, idx: usize, w: &mut Window, cx: &mut Context<Self>) {
        let hits = self.hits_c.borrow().clone();
        let Some(hit) = hits.iter().find(|h| h.idx == idx).copied() else { return };
        let Some(l) = self.levels_now.get(idx).cloned() else { return };
        if hit.off != 0 {
            // An arrow: scroll the prices to show its line.
            self.scroll_to_price(l.price);
            cx.notify();
            return;
        }
        match l.tap {
            LevelTap::Position(s) => crate::shell::open_detail(cx, "position", &s, w),
            LevelTap::Order(id) => crate::shell::open_detail(cx, "order", &id, w),
            LevelTap::Move | LevelTap::Advice(_) | LevelTap::None => {}
        }
    }

    fn scroll_to_price(&mut self, price: f64) {
        let (lo, hi) = (self.cy.lo, self.cy.hi);
        let span = hi - lo;
        self.c_auto = false;
        if price > hi {
            self.cy.target(price + span * 0.2 - span, price + span * 0.2, false);
        } else if price < lo {
            self.cy.target(price - span * 0.2, price - span * 0.2 + span, false);
        }
    }

    // ------------------------------------------------------------------ pointer

    /// The tag under the pointer.
    pub(super) fn level_at(&self, x: f32, y: f32) -> Option<usize> {
        self.hits_c.borrow().iter().find(|h| h.contains(x, y)).map(|h| h.idx)
    }

    pub(super) fn cursor_for(&self, x: f32, y: f32) -> CursorStyle {
        let g = self.geo_c.get();
        if self.level_at(x, y).is_some() || (!self.c_auto && g.on_auto(x, y)) {
            CursorStyle::PointingHand
        } else if g.on_price_axis(x, y) {
            CursorStyle::ResizeUpDown
        } else if g.on_time_axis(x, y) {
            CursorStyle::ResizeLeftRight
        } else {
            CursorStyle::Crosshair
        }
    }

    /// The left button went down on a chart.
    pub(super) fn press(
        &mut self,
        x: f32,
        y: f32,
        clicks: usize,
        shift: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if clicks == 2 {
            self.reset_views();
            cx.notify();
            return;
        }
        if let Some(i) = self.level_at(x, y) {
            self.level_tap(i, w, cx);
            return;
        }
        let g = self.geo_c.get();
        if !self.c_auto && g.on_auto(x, y) {
            self.c_auto = true;
            cx.notify();
            return;
        }
        if g.on_price_axis(x, y) {
            self.gesture = Some(Gesture::PriceAxis { y });
            return;
        }
        if g.on_time_axis(x, y) {
            self.gesture = Some(Gesture::TimeAxis { x });
            return;
        }
        if shift || self.selecting {
            self.selection = None;
            self.gesture = Some(Gesture::Select { a: g.item_at(x) });
            return;
        }
        self.cv.drag_start();
        self.gesture = Some(Gesture::Pan {
            x0: x,
            y0: y,
            lx: x,
            ly: y,
            lt: Instant::now(),
            vel: 0.0,
            moved: false,
        });
    }

    /// The pointer moved over a chart (with the button down or not).
    pub(super) fn moved(&mut self, x: f32, y: f32, pressed: bool, cx: &mut Context<Self>) {
        self.ptr_c = Some((x, y));
        self.hl_c = self.level_at(x, y);
        let g = self.geo_c.get();
        self.hover_price = g.contains(x, y).then(|| g.price_at(y));
        self.hover_t =
            g.bar_at(x).filter(|_| x <= g.x + g.w).and_then(|i| self.bars.get(i)).map(|b| b.t);
        self.cursor = self.cursor_for(x, y);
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
            Gesture::Pan { x0, y0, lx, ly, lt, vel, moved } => {
                let (ddx, ddy) = (x - lx, y - ly);
                let moved = moved || (x - x0).abs() + (y - y0).abs() > 3.0;
                let now = Instant::now();
                let dt = now.duration_since(lt).as_secs_f64().max(1e-3);
                let per = f64::from(g.bw.max(0.05));
                self.cv.drag_by(f64::from(ddx) / per);
                if !self.c_auto {
                    let k = f64::from(ddy) / f64::from(g.h.max(1.0)) * (self.cy.hi - self.cy.lo);
                    self.cy.target(self.cy.lo + k, self.cy.hi + k, true);
                }
                // Velocity in items per second, smoothed over the last moves.
                let v_now = f64::from(ddx) / per / dt;
                let vel = vel * 0.6 + v_now * 0.4;
                self.gesture = Some(Gesture::Pan { x0, y0, lx: x, ly: y, lt: now, vel, moved });
            }
            Gesture::PriceAxis { y: y0 } => {
                self.c_auto = false;
                let mid = (self.cy.lo + self.cy.hi) / 2.0;
                let half = (self.cy.hi - self.cy.lo) / 2.0 * (f64::from(y - y0) * 0.008).exp();
                self.cy.target(mid - half, mid + half, true);
                self.gesture = Some(Gesture::PriceAxis { y });
            }
            Gesture::TimeAxis { x: x0 } => {
                let f = (f64::from(-(x - x0)) * 0.006).exp();
                let anchor = if self.cv.is_at_end() { 1.0 } else { 0.5 };
                self.cv.zoom_at(f, anchor);
                self.gesture = Some(Gesture::TimeAxis { x });
            }
            Gesture::Select { a } => {
                let n = self.bars.len();
                let i0 = (a.floor().max(0.0) as usize).min(n.saturating_sub(1));
                let i1 = (g.item_at(x).floor().max(0.0) as usize).min(n.saturating_sub(1));
                self.selection = Some((i0.min(i1), i0.max(i1)));
            }
        }
        cx.notify();
    }

    /// The left button went up: a pan ends with its fling, a click without a move picks.
    pub(super) fn release(&mut self, cx: &mut Context<Self>) {
        let Some(gs) = self.gesture.take() else { return };
        if let Gesture::Pan { x0, y0, vel, moved, lt, .. } = gs {
            // A pause before letting go stops the fling.
            let vel = if lt.elapsed().as_millis() > 80 { 0.0 } else { vel };
            self.cv.drag_end(if moved { vel } else { 0.0 });
            if !moved {
                self.click(x0, y0, cx);
            }
        }
        cx.notify();
    }

    /// A plain click: a candle picks (and lets go of) its bar, anywhere else drops the pick.
    fn click(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let g = self.geo_c.get();
        // A news mark under the bars opens the news of that day.
        if y > g.y + g.h - 16.0
            && y <= g.y + g.h + 4.0
            && let Some(i) = g.bar_at(x)
            && let Some(bar) = self.bars.get(i)
        {
            // The geometry is of the last paint: right after a symbol switch it can still
            // hold the old symbol's bars, so every index is checked.
            let t0 = bar.t;
            let t1 = self.bars.get(i + 1).map_or(t0 + self.tf.minutes() * 60, |b| b.t);
            if self.open_news_at(t0, t1, cx) {
                return;
            }
        }
        let on = bar_under(&self.bars, g.bar_at(x), |b| {
            y >= g.y_of(b.h) - 6.0 && y <= g.y_of(b.l) + 6.0
        });
        self.selection = on.map(|i| (i, i)).filter(|picked| self.selection != Some(*picked));
    }

    /// The wheel or the trackpad: vertical zooms around the bar under the pointer,
    /// horizontal pans.
    pub(super) fn wheel(&mut self, dx: f32, dy: f32, x: f32) {
        let g = self.geo_c.get();
        if dy.abs() > dx.abs() {
            let anchor = f64::from(((x - g.x) / g.w.max(1.0)).clamp(0.0, 1.0));
            self.cv.zoom_at((f64::from(-dy) * 0.0025).exp(), anchor);
        } else if g.bw > 0.0 {
            self.cv.drag_start();
            self.cv.drag_by(f64::from(dx) / f64::from(g.bw));
            self.cv.drag_end(0.0);
        }
    }

    /// Keys: pan by a quarter of the view, zoom at the right edge (or the middle).
    pub(super) fn key_pan(&mut self, d: f64) {
        let to = self.cv.start + d * self.cv.span * 0.25;
        self.cv.animate_to(Some(to), None, 0.25);
    }

    pub(super) fn key_zoom(&mut self, f: f64) {
        let v = &mut self.cv;
        let anchor = if v.is_at_end() { 1.0 } else { 0.5 };
        let at = v.start + v.span * anchor;
        let span = (v.span * f).clamp(v.min_span, v.max_span);
        v.animate_to(Some(at - span * anchor), Some(span), 0.2);
    }
}

/// The bar a click at the geometry's index `at` hits, if that index is one of `bars` and
/// `hit` says the pointer is on it. The geometry is of the last paint, so right after a
/// symbol switch `at` can point past the new symbol's bars (a crash on 2026-12-01).
fn bar_under(
    bars: &[crate::data::models::Bar],
    at: Option<usize>,
    hit: impl Fn(&crate::data::models::Bar) -> bool,
) -> Option<usize> {
    at.filter(|&i| bars.get(i).is_some_and(&hit))
}
