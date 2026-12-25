//! A chip: a small label to press.

use gpui::{Div, ElementId, Hsla, SharedString, Stateful, div, prelude::*, px};

use crate::theme::{self as t, cap};

/// A chip: small label with an optional leading dot; click to act.
pub fn chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    dot: Option<Hsla>,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(7.))
        .py(px(2.))
        .border_1()
        .border_color(if active { t::c(0.6) } else { t::c(0.2) })
        .when(active, |d| d.bg(t::c(0.14)))
        .cursor_pointer()
        .hover(|s| s.bg(t::c(0.08)))
        .when_some(dot, |d, c| d.child(div().size(px(5.)).rounded_full().bg(c)))
        .child(cap(label.into(), 9.5, if active { t::acc_hi() } else { t::text_a(0.75) }))
}
