//! The morph between candles and Point & Figure (a port of `morph.dart`): each bar flies
//! from its candle to the cell of the column it built, so the eye sees which bars made
//! which column. `k` runs 0 (candles) → 1 (P&F).

use std::rc::Rc;

use gpui::{Bounds, Pixels, prelude::*};
use nt_data::Bar;
use nt_kit::hud::{origin, paint, rect};
use nt_kit::theme as t;

use crate::pnf::Built;

pub fn morph(
    bars: Rc<Vec<Bar>>,
    built: Rc<std::cell::RefCell<Option<Built>>>,
    k: f32,
) -> impl IntoElement {
    paint(move |b, w, _| {
        if let Some(bt) = built.borrow().as_ref() {
            paint_morph(b, w, &bars, bt, nt_motion::ease_in_out(k));
        }
    })
    .size_full()
}

fn paint_morph(b: Bounds<Pixels>, w: &mut gpui::Window, bars: &[Bar], bt: &Built, k: f32) {
    let (x, y, wd, h) = origin(&b);
    let pw = wd - 60.0;
    let ch = &bt.chart;
    if ch.columns.is_empty() || bars.is_empty() {
        return;
    }
    // P&F layout of the last columns that fit.
    let cell = 10.0f32;
    let ncols = ((pw / cell) as usize).min(ch.columns.len());
    let first = ch.columns.len() - ncols;
    let i_start = ch.columns[first].i0;
    let lo = ch.columns[first..].iter().map(|c| c.lo).min().unwrap_or(0);
    let hi = ch.columns[first..].iter().map(|c| c.hi).max().unwrap_or(1);
    let cell = cell.min(h / (hi - lo + 2) as f32);
    let x0 = x + pw - ncols as f32 * cell;
    let bottom = y + h - (h - (hi - lo + 1) as f32 * cell) / 2.0;
    // Candle layout of the same bars.
    let vis = &bars[i_start.min(bars.len() - 1)..];
    let bw = pw / vis.len().max(1) as f32;
    let plo = vis.iter().map(|b| b.l).fold(f64::INFINITY, f64::min);
    let phi = vis.iter().map(|b| b.h).fold(f64::NEG_INFINITY, f64::max);
    let yp = |p: f64| y + ((phi - p) / (phi - plo).max(1e-9)) as f32 * h;
    let mut col = first;
    for (j, bar) in vis.iter().enumerate() {
        let i = i_start + j;
        while col + 1 < ch.columns.len() && ch.columns[col].i1 < i {
            col += 1;
        }
        let c = &ch.columns[col];
        let lv = ch.scale.level(bar.c).round() as i64;
        let lv = lv.clamp(c.lo, c.hi);
        let (cx0, cy0, cw0, chh0) = (
            x + j as f32 * bw,
            yp(bar.o.max(bar.c)),
            (bw * 0.6).max(1.0),
            (yp(bar.o.min(bar.c)) - yp(bar.o.max(bar.c))).max(1.0),
        );
        let (cx1, cy1, cw1, chh1) = (
            x0 + (col - first) as f32 * cell + 1.0,
            bottom - ((lv - lo) as f32 + 1.0) * cell + 1.0,
            cell - 2.0,
            cell - 2.0,
        );
        let l = |a: f32, b: f32| a + (b - a) * k;
        let up = bar.c >= bar.o;
        let colr = if k < 0.5 {
            if up { t::up_c() } else { t::down_c() }
        } else if c.is_x() {
            t::up_c()
        } else {
            t::down_c()
        };
        rect(w, l(cx0, cx1), l(cy0, cy1), l(cw0, cw1), l(chh0, chh1), t::alpha(colr, 0.75));
    }
}
