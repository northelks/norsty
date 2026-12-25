//! A modal frame over a dimmed backdrop.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, Div, ElementId, IntoElement, SharedString, div,
    prelude::*, px, relative,
};

use crate::layout::frame_lines;
use crate::theme::{self as t, cap, num};

/// A modal frame over a dimmed backdrop. The owner draws it while open, handles Esc
/// through its own key context, and supplies the buttons.
pub fn modal(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    width: f32,
    body: impl IntoElement,
    buttons: Vec<AnyElement>,
) -> Div {
    let title: SharedString = title.into();
    let id = id.into();
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(t::alpha(t::bg0(), 0.62))
        .occlude()
        .child(
            div()
                .id(id.clone())
                .w(px(width))
                .max_h(relative(0.86))
                .relative()
                .bg(t::bg1())
                .flex()
                .flex_col()
                .child(frame_lines(t::c(0.5)))
                .child(
                    div()
                        .px(px(16.))
                        .pt(px(12.))
                        .pb(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(cap(title.to_uppercase(), 12.0, t::acc_hi()))
                        .child(div().flex_1())
                        .child(num("ESC", 9.0, t::faint())),
                )
                .child(
                    div()
                        .id("modal-body")
                        .px(px(16.))
                        .pb(px(12.))
                        .flex_1()
                        .min_h(px(0.))
                        .overflow_y_scroll()
                        .child(body),
                )
                .when(!buttons.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(16.))
                            .py(px(10.))
                            .border_t_1()
                            .border_color(t::c(0.12))
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .children(buttons)
                            .with_animation(
                                "modal-buttons",
                                Animation::new(Duration::from_millis(260)),
                                |d, k| d.opacity(((k - 0.5) * 2.0).clamp(0.0, 1.0)),
                            ),
                    )
                })
                .with_animation(
                    id,
                    Animation::new(crate::motion::SLOW).with_easing(crate::motion::ease),
                    |d, k| d.opacity(0.3 + 0.7 * k).mt(px(-10.0 * (1.0 - k))),
                ),
        )
}
