//! A key hint.

use gpui::{Div, SharedString, div, prelude::*, px};

use crate::theme::{self as t, num};

/// A key hint: ⌘K.
pub fn kbd(k: impl Into<SharedString>) -> Div {
    div().px(px(4.)).border_1().border_color(t::c(0.25)).child(num(k, 9.5, t::dim()))
}
