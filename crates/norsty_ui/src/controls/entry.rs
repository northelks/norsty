//! An entry of a side list: what a section shows on its left, one picked.

use gpui::{Div, ElementId, Hsla, SharedString, Stateful, div, prelude::*, px};

use crate::theme::{self as t, cap, num};

/// A name in the entry's colour, a line about it, a word at the right (its state) with a dot
/// of the state's colour.
pub fn entry(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    about: impl Into<SharedString>,
    state: Option<(SharedString, Hsla)>,
    colour: Hsla,
    picked: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(3.))
        .pl(px(10.))
        .pr(px(10.))
        .py(px(if t::dense() { 5. } else { 8. }))
        .border_l_2()
        .border_color(if picked { colour } else { t::alpha(colour, 0.0) })
        .cursor_pointer()
        .when(picked, |d| d.bg(t::alpha(colour, 0.09)))
        .when(!picked, |d| d.hover(|d| d.bg(t::c(0.05))))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().flex_1().min_w(px(0.)).overflow_hidden().child(num(
                    name,
                    12.0,
                    if picked { colour } else { t::text() },
                )))
                .children(state.map(|(word, c)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(div().size(px(5.)).rounded_full().bg(c))
                        .child(cap(word, 8.5, c))
                })),
        )
        .child(t::body(about, 10.0, t::text_a(if picked { 0.8 } else { 0.6 })))
}
