//! A tooltip.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyView, App, Context, IntoElement, Render, SharedString, Window, div,
    prelude::*, px,
};

use crate::theme::{self as t};

pub struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(360.))
            .px(px(8.))
            .py(px(5.))
            .bg(t::bg1())
            .border_1()
            .border_color(t::c(0.4))
            .child(t::body(self.0.clone(), 11.0, t::text_a(0.88)))
            .with_animation("tip", Animation::new(Duration::from_millis(140)), |d, k| d.opacity(k))
    }
}

pub fn tooltip_view(s: SharedString, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Tip(s)).into()
}
