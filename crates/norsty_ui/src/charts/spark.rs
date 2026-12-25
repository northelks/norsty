//! A small line without axes.

use gpui::{Hsla, IntoElement, prelude::*, px};

use crate::draw::{origin, paint, poly};
use crate::theme::{self as t};

/// A small sparkline.
pub fn spark(v: Vec<f64>, c: Hsla, wd: f32, h: f32) -> impl IntoElement {
    paint(move |b, w, _| {
        if v.len() < 2 {
            return;
        }
        let (x, y, bw, bh) = origin(&b);
        let lo = v.iter().cloned().fold(f64::INFINITY, f64::min);
        let hi = v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let span = if hi - lo == 0.0 { 1.0 } else { hi - lo };
        let pts: Vec<_> = v
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (x + i as f32 / (v.len() - 1) as f32 * bw, y + bh - ((p - lo) / span) as f32 * bh)
            })
            .collect();
        poly(w, &pts, 1.0, t::alpha(c, 0.8));
    })
    .w(px(wd))
    .h(px(h))
}
