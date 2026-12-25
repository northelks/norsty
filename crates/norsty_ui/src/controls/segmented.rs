//! Segments: one of several.

use std::rc::Rc;

use gpui::{App, Div, Window, div, prelude::*, px};

use crate::controls::OnIdx;
use crate::theme::{self as t, cap};

/// Segments: one of several, the picked one filled.
pub fn segmented(
    id: &'static str,
    items: &[&str],
    picked: usize,
    f: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> Div {
    let f: OnIdx = Rc::new(f);
    div().flex().border_1().border_color(t::c(0.24)).children(items.iter().enumerate().map(
        |(i, s)| {
            let on = i == picked;
            let f = f.clone();
            div()
                .id((id, i))
                .px(px(9.))
                .py(px(3.))
                .cursor_pointer()
                .when(i > 0, |d| d.border_l_1().border_color(t::c(0.18)))
                .when(on, |d| d.bg(t::c(0.2)))
                .when(!on, |d| d.hover(|s| s.bg(t::c(0.07))))
                .child(cap(s.to_uppercase(), 9.5, if on { t::acc_hi() } else { t::dim() }))
                .on_click(move |_, w, cx| f(&i, w, cx))
        },
    ))
}
