//! A badge: a word on a state.

use gpui::{Div, SharedString, div, prelude::*, px};

use crate::theme::{self as t, cap};

/// Badge kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeKind {
    Info,
    Ok,
    Warn,
    Bad,
    Stale,
    Preview,
    Experimental,
}

pub fn badge(text: impl Into<SharedString>, k: BadgeKind) -> Div {
    let c = match k {
        BadgeKind::Info | BadgeKind::Preview => t::acc(),
        BadgeKind::Ok => t::acc_hi(),
        BadgeKind::Warn | BadgeKind::Stale | BadgeKind::Experimental => t::agent(),
        BadgeKind::Bad => t::alert(),
    };
    div()
        .px(px(5.))
        .py(px(1.))
        .border_1()
        .border_color(t::alpha(c, 0.6))
        .bg(t::alpha(c, 0.1))
        .child(cap(text.into().to_uppercase(), 8.5, c))
}
