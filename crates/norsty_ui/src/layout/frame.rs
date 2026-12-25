//! A region of the HUD: its caption, the tick line and the corner brackets.

use gpui::{AnyElement, Div, Hsla, IntoElement, div, prelude::*, px};

use crate::draw::{hline, origin, paint, vline};
use crate::theme::{self as t, cap};

/// A region of the HUD: a caption with a short code and a tick line, corner brackets and
/// no box. The caller sizes it.
pub fn frame(
    title: &str,
    code: Option<String>,
    trailing: Option<AnyElement>,
    child: impl IntoElement,
) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .min_h(px(0.))
        .min_w(px(0.))
        .px(px(10.))
        .py(px(8.))
        .child(
            paint(|b, w, _| {
                let (x, y, wd, h) = origin(&b);
                let c = t::line_hi();
                let l = 9.0;
                for (cx, cy, dx, dy) in [
                    (x, y, 1.0, 1.0),
                    (x + wd - 1.0, y, -1.0, 1.0),
                    (x, y + h - 1.0, 1.0, -1.0),
                    (x + wd - 1.0, y + h - 1.0, -1.0, -1.0),
                ] {
                    hline(w, cx, cx + l * dx, cy, 1.0, c);
                    vline(w, cx, cy, cy + l * dy, 1.0, c);
                }
            })
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(8.))
                .child(cap(title.to_uppercase(), 12.0, t::text_a(0.8)))
                .children(
                    code.map(|c| cap(c.to_uppercase(), 8.5, t::alpha(t::alert(), 0.85)).pb(px(1.))),
                )
                .child(div().flex_1())
                .children(trailing),
        )
        .child(div().h(px(4.)))
        .child(ticks())
        .child(div().h(px(6.)))
        .child(div().flex_1().min_h(px(0.)).flex().flex_col().child(child))
}

/// A hairline with small ticks under a caption.
pub fn ticks() -> impl IntoElement {
    paint(|b, w, _| {
        let (x, y, wd, h) = origin(&b);
        hline(w, x, x + wd, y + h - 1.0, 1.0, t::line());
        hline(w, x, x + wd.min(36.0), y + h - 1.5, 2.0, t::c(0.7));
        let mut tx = x + 48.0;
        while tx < x + wd {
            vline(w, tx, y, y + h, 1.0, t::line());
            tx += 24.0;
        }
    })
    .w_full()
    .h(px(4.))
}

/// Four corner brackets over the whole parent (absolute).
pub fn corners(c: Hsla, l: f32) -> impl IntoElement {
    paint(move |b, w, _| {
        let (x, y, wd, h) = origin(&b);
        for (cx, cy, dx, dy) in [
            (x, y, 1.0, 1.0),
            (x + wd - 1.0, y, -1.0, 1.0),
            (x, y + h - 1.0, 1.0, -1.0),
            (x + wd - 1.0, y + h - 1.0, -1.0, -1.0),
        ] {
            hline(w, cx, cx + l * dx, cy, 1.0, c);
            vline(w, cx, cy, cy + l * dy, 1.0, c);
        }
    })
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A hairline frame with brighter corners (absolute over the parent).
pub fn frame_lines(c: Hsla) -> impl IntoElement {
    paint(move |b, w, _| {
        let (x, y, wd, h) = origin(&b);
        let faint = crate::theme::alpha(c, c.a * 0.4);
        hline(w, x, x + wd, y, 1.0, faint);
        hline(w, x, x + wd, y + h - 1.0, 1.0, faint);
        vline(w, x, y, y + h, 1.0, faint);
        vline(w, x + wd - 1.0, y, y + h, 1.0, faint);
        let l = 12.0;
        for (cx, cy, dx, dy) in [
            (x, y, 1.0, 1.0),
            (x + wd - 1.0, y, -1.0, 1.0),
            (x, y + h - 1.0, 1.0, -1.0),
            (x + wd - 1.0, y + h - 1.0, -1.0, -1.0),
        ] {
            hline(w, cx, cx + l * dx, cy, 1.5, c);
            vline(w, cx, cy, cy + l * dy, 1.5, c);
        }
    })
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
