//! Tabs.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, App, Div, ElementId, SharedString, Window, div, prelude::*, px,
    relative,
};

use crate::controls::OnIdx;
use crate::theme::{self as t, cap};

/// Tabs with an underline that slides to the picked one.
pub fn tabs(
    id: &'static str,
    items: &[SharedString],
    picked: usize,
    f: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> Div {
    let f: OnIdx = Rc::new(f);
    div().flex().items_end().gap(px(2.)).children(items.iter().enumerate().map(|(i, s)| {
        let on = i == picked;
        let f = f.clone();
        let under = div().h(px(2.)).w_full().bg(t::acc_hi());
        div()
            .id((id, i))
            .flex()
            .flex_col()
            .px(px(10.))
            .pt(px(4.))
            .cursor_pointer()
            .hover(|s| s.bg(t::c(0.05)))
            .child(cap(s.to_uppercase(), 10.5, if on { t::acc_hi() } else { t::dim() }))
            .child(div().h(px(4.)))
            .child(if on {
                under
                    .with_animation(
                        ElementId::NamedInteger("tab-under".into(), picked as u64),
                        Animation::new(Duration::from_millis(180)).with_easing(crate::motion::ease),
                        |d, k| d.w(relative(k)),
                    )
                    .into_any_element()
            } else {
                div().h(px(2.)).into_any_element()
            })
            .on_click(move |_, w, cx| f(&i, w, cx))
    }))
}
