//! Progress: a thin line, and a chart that draws itself.

use std::time::Duration;

use gpui::{Animation, AnimationExt, AnyElement, ElementId, Hsla, div, prelude::*, px, relative};

use crate::draw::{hline, origin, paint, rect};
use crate::theme::{self as t};

/// A thin progress line; `None` runs an endless scan.
pub fn progress(v: Option<f64>, c: Hsla) -> AnyElement {
    match v {
        Some(v) => {
            let v = v.clamp(0.0, 1.0) as f32;
            paint(move |b, w, _| {
                let (x, y, wd, h) = origin(&b);
                hline(w, x, x + wd, y + h / 2.0, 1.0, t::c(0.15));
                hline(w, x, x + wd * v, y + h / 2.0 - 0.5, 2.0, c);
            })
            .w_full()
            .h(px(4.))
            .into_any_element()
        }
        None => div()
            .w_full()
            .h(px(4.))
            .relative()
            .child(div().absolute().top(px(1.)).h(px(2.)).w(relative(0.25)).bg(c))
            .with_animation("scan", Animation::new(Duration::from_millis(1200)).repeat(), |d, k| {
                d.pl(relative(k * 0.75))
            })
            .into_any_element(),
    }
}

/// The candles of [`candle_loader`] in tenths of its height from the bottom: open, close,
/// low, high.
const CANDLES: [(f32, f32, f32, f32); 11] = [
    (1.6, 2.6, 1.0, 3.0),
    (2.6, 2.0, 1.5, 3.1),
    (2.0, 3.6, 1.7, 4.0),
    (3.6, 4.7, 3.2, 5.3),
    (4.7, 3.9, 3.4, 5.0),
    (3.9, 3.3, 2.6, 4.4),
    (3.3, 5.1, 3.0, 5.5),
    (5.1, 6.5, 4.8, 6.9),
    (6.5, 5.8, 5.3, 7.3),
    (5.8, 7.6, 5.5, 8.1),
    (7.6, 8.7, 7.1, 9.4),
];

/// Loading as a small candle chart drawing itself: the candles come one by one with the
/// progress, the newest grows from its open to its close; with no progress known the chart
/// loops. An optional line under it.
pub fn candle_loader(
    id: impl Into<ElementId>,
    progress: Option<f64>,
    height: f32,
    label: Option<String>,
) -> AnyElement {
    let drawing = div().h(px(height)).w(px(height * 1.4)).opacity(0.85).with_animation(
        id,
        Animation::new(Duration::from_millis(2600)).repeat(),
        move |d, k| {
            // The loop rests on the whole chart for its last moments.
            let fill = progress.map_or((k * 1.15).min(1.0), |v| v.clamp(0.0, 1.0) as f32);
            d.child(
                paint(move |b, w, _| {
                    let (x0, y0, wd, h) = origin(&b);
                    let step = wd / CANDLES.len() as f32;
                    let body = (step * 0.56).round().max(2.0);
                    let y = |level: f32| y0 + h * (1.0 - level / 10.0);
                    for (i, (open, close, low, high)) in CANDLES.into_iter().enumerate() {
                        let centre = x0 + (i as f32 + 0.5) * step;
                        let grown = (fill * CANDLES.len() as f32 - i as f32).clamp(0.0, 1.0);
                        if grown <= 0.0 {
                            rect(w, centre - 1.0, y(open) - 1.0, 2.0, 2.0, t::c(0.16));
                            continue;
                        }
                        let colour = if close >= open { t::up_c() } else { t::down_c() };
                        let reach = |to: f32| open + (to - open) * grown;
                        let (top, bottom) = (y(reach(high)), y(reach(low)));
                        rect(w, centre - 0.5, top, 1.0, bottom - top, colour);
                        let now = reach(close);
                        let (top, bottom) = (y(open.max(now)), y(open.min(now)));
                        rect(w, centre - body / 2.0, top, body, (bottom - top).max(1.0), colour);
                    }
                })
                .size_full(),
            )
        },
    );
    match label {
        None => drawing.into_any_element(),
        Some(l) => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(drawing)
            .child(crate::theme::num(l, 11.0, t::text_a(0.5)))
            .into_any_element(),
    }
}
