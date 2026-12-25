//! Rows and pairs: a name and what it says.

use gpui::{Div, Hsla, IntoElement, SharedString, div, prelude::*, px};

use crate::theme::{self as t, Reg, cap, num};

/// A row: caption on the left, a control on the right (settings, forms).
pub fn field_row(
    label: impl Into<SharedString>,
    hint: Option<SharedString>,
    control: impl IntoElement,
    reg: Reg,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .py(px(6.))
        .border_b_1()
        .border_color(t::c(0.08))
        .child(
            div()
                .w(px(240.))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .child(t::body(label.into(), 12.0, reg.body()))
                .children(hint.map(|h| t::body(h, 10.0, t::faint()))),
        )
        .child(div().flex_1().min_w(px(0.)).flex().items_center().child(control))
}

/// A labelled key-value pair stacked vertically.
pub fn kv(k: impl Into<SharedString>, v: impl Into<SharedString>, c: Hsla) -> Div {
    div()
        .flex()
        .flex_col()
        .child(cap(k.into().to_uppercase(), 8.5, t::faint()))
        .child(num(v, 12.5, c))
}

/// A fact on a line of its own: its name, then what it says (it wraps).
pub fn fact(k: impl Into<SharedString>, v: impl Into<SharedString>, c: Hsla) -> Div {
    div()
        .flex()
        .gap(px(12.))
        .py(px(3.))
        .border_b_1()
        .border_color(t::c(0.05))
        .child(div().w(px(150.)).flex_shrink_0().child(cap(k.into().to_uppercase(), 9.0, t::dim())))
        .child(div().flex_1().min_w(px(0.)).child(t::body(v, 11.5, c)))
}
