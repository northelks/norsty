//! Toasts with a time line.

use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, Context, Hsla, IntoElement, Render, SharedString, Task, Window, div,
    prelude::*, px, relative,
};

use crate::theme::{self as t, cap};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Ok,
    Warn,
    /// Approvals, risk, rejected orders: a red frame that breathes twice.
    Important,
}

#[derive(Clone)]
pub struct Toast {
    id: u64,
    pub title: SharedString,
    pub body: SharedString,
    pub kind: ToastKind,
    shown: Instant,
    life: Duration,
    paused_for: Duration,
    paused_at: Option<Instant>,
}

impl Toast {
    fn left(&self) -> f32 {
        let paused = self.paused_for + self.paused_at.map_or(Duration::ZERO, |p| p.elapsed());
        let used = self.shown.elapsed().saturating_sub(paused);
        1.0 - (used.as_secs_f32() / self.life.as_secs_f32()).clamp(0.0, 1.0)
    }
}

/// The toast stack at the top right. Hovering pauses the time line.
pub struct Toasts {
    list: Vec<Toast>,
    next: u64,
    _tick: Option<Task<()>>,
}

impl Toasts {
    pub fn new() -> Self {
        Self { list: Vec::new(), next: 0, _tick: None }
    }

    pub fn push(
        &mut self,
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
        kind: ToastKind,
        cx: &mut Context<Self>,
    ) {
        self.next += 1;
        let life = if kind == ToastKind::Important {
            Duration::from_secs(12)
        } else {
            Duration::from_secs(5)
        };
        self.list.insert(
            0,
            Toast {
                id: self.next,
                title: title.into(),
                body: body.into(),
                kind,
                shown: Instant::now(),
                life,
                paused_for: Duration::ZERO,
                paused_at: None,
            },
        );
        self.list.truncate(6);
        if self._tick.is_none() {
            self._tick = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                    let alive = this
                        .update(cx, |m, cx| {
                            m.list.retain(|t| t.left() > 0.0);
                            cx.notify();
                            !m.list.is_empty()
                        })
                        .unwrap_or(false);
                    if !alive {
                        let _ = this.update(cx, |m, _| m._tick = None);
                        break;
                    }
                }
            }));
        }
        cx.notify();
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

impl Default for Toasts {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for Toasts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap(px(8.)).w(px(340.)).children(self.list.iter().map(|toast| {
            let id = toast.id;
            let c: Hsla = match toast.kind {
                ToastKind::Important => t::alert(),
                ToastKind::Warn => t::agent(),
                ToastKind::Ok => t::acc_hi(),
                ToastKind::Info => t::acc(),
            };
            let left = toast.left();
            let important = toast.kind == ToastKind::Important;
            div()
                .id(("toast", id))
                .occlude()
                .relative()
                .bg(t::alpha(t::bg1(), 0.97))
                .border_1()
                .border_color(t::alpha(c, 0.55))
                .on_hover(cx.listener(move |m, h: &bool, _, cx| {
                    if let Some(t) = m.list.iter_mut().find(|t| t.id == id) {
                        if *h {
                            t.paused_at = Some(Instant::now());
                        } else if let Some(p) = t.paused_at.take() {
                            t.paused_for += p.elapsed();
                        }
                    }
                    cx.notify();
                }))
                .on_click(cx.listener(move |m, _, _, cx| {
                    m.list.retain(|t| t.id != id);
                    cx.notify();
                }))
                .child(div().h(px(2.)).w(relative(left)).bg(t::alpha(c, 0.8)))
                .child(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(cap(toast.title.to_uppercase(), 10.5, c))
                        .when(!toast.body.is_empty(), |d| {
                            d.child(t::body(toast.body.clone(), 11.5, t::text_a(0.85)))
                        }),
                )
                .with_animation(
                    ("toast-in", id),
                    Animation::new(Duration::from_millis(if important { 1400 } else { 200 })),
                    move |d, k| {
                        // Slide in over the first 200 ms; important ones breathe twice.
                        let kin = (k * if important { 7.0 } else { 1.0 }).min(1.0);
                        let d = d.ml(px(40.0 * (1.0 - crate::motion::ease(kin)))).opacity(kin);
                        if important {
                            let b =
                                ((k * 2.0 * std::f32::consts::TAU).sin() * 0.5 + 0.5) * (1.0 - k);
                            d.border_color(t::alpha(t::alert(), 0.55 + 0.45 * b))
                        } else {
                            d
                        }
                    },
                )
        }))
    }
}
