//! An empty place.

use gpui::{Div, SharedString, div, prelude::*, px};

use crate::theme::{self as t, cap};

/// An empty state: what is missing and what to do.
pub fn empty(title: impl Into<SharedString>, hint: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .py(px(24.))
        .size_full()
        .child(cap(title.into().to_uppercase(), 11.0, t::dim()))
        .child(t::body(hint.into(), 11.0, t::faint()))
}

/// One line where an answer will stand: "reading…", or why it did not come.
pub fn waiting(word: impl Into<SharedString>) -> Div {
    div().p(px(16.)).child(cap(word, 11.0, t::dim()))
}
