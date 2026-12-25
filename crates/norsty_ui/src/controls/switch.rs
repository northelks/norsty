//! A switch and a check box.

use gpui::{App, Div, ElementId, SharedString, Stateful, Window, div, prelude::*, px};

use crate::icons::{Icon, icon};
use crate::theme::{self as t, cap};

/// A switch: a short track with a sliding block.
pub fn toggle(
    id: impl Into<ElementId>,
    on: bool,
    f: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let c = if on { t::acc_hi() } else { t::c(0.4) };
    div()
        .id(id)
        .w(px(30.))
        .h(px(14.))
        .flex_shrink_0()
        .border_1()
        .border_color(t::alpha(c, 0.7))
        .when(on, |d| d.bg(t::c(0.18)))
        .cursor_pointer()
        .relative()
        .child(
            div()
                .absolute()
                .top(px(2.))
                .left(px(if on { 16. } else { 2. }))
                .w(px(10.))
                .h(px(8.))
                .bg(c),
        )
        .on_click(move |_, w, cx| f(&!on, w, cx))
}

/// A check box with a label.
pub fn checkbox(
    id: impl Into<ElementId>,
    on: bool,
    label: impl Into<SharedString>,
    f: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(7.))
        .cursor_pointer()
        .child(
            div()
                .size(px(12.))
                .border_1()
                .border_color(if on { t::acc_hi() } else { t::c(0.4) })
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| d.child(icon(Icon::Check, 10.0, t::acc_hi()))),
        )
        .child(cap(label.into(), 10.0, t::text_a(0.8)))
        .on_click(move |_, w, cx| f(&!on, w, cx))
}
