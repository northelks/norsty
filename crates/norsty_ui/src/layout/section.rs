//! The heading of a part of a screen.

use gpui::{Div, SharedString, div, prelude::*, px};

use crate::theme::{self as t, cap};

/// A small heading in the calm register.
pub fn heading(s: impl Into<SharedString>) -> Div {
    div().pt(px(14.)).pb(px(6.)).child(cap(s.into().to_uppercase(), 11.0, t::acc_hi()))
}

/// [`heading`] with a line under it, over rows.
pub fn section(s: impl Into<SharedString>) -> Div {
    div().pt(px(10.)).pb(px(4.)).border_b_1().border_color(t::c(0.08)).child(cap(
        s.into().to_uppercase(),
        10.0,
        t::acc_hi(),
    ))
}
