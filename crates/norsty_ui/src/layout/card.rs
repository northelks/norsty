//! A card: a thin frame in a colour over a hint of it.

use gpui::{Div, Hsla, div, prelude::*, px};

use crate::theme as t;

pub fn card(c: Hsla) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(10.))
        .border_1()
        .border_color(t::alpha(c, 0.28))
        .bg(t::alpha(c, 0.04))
}
