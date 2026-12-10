//! Everything that floats (plan 3, "Pop-ups" and "Modal"): tooltips, menus with keyboard
//! moves and type-to-jump, toasts with a time line, modal frames with a dimmed backdrop.

use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, AnyView, App, Context, Div, ElementId, EventEmitter,
    FocusHandle, Focusable, Hsla, KeyBinding, KeyDownEvent, Render, SharedString, Task, Window,
    actions, div, prelude::*, px, relative,
};

use crate::hud::{corners, frame_lines};
use crate::icons::{Icon, icon};
use crate::theme::{self as t, cap, num};

// ── tooltip ─────────────────────────────────────────────────────────────────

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

// ── menu ────────────────────────────────────────────────────────────────────

actions!(nt_menu, [MenuUp, MenuDown, MenuPick, MenuClose]);

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", MenuUp, Some("Menu")),
        KeyBinding::new("k", MenuUp, Some("Menu")),
        KeyBinding::new("down", MenuDown, Some("Menu")),
        KeyBinding::new("j", MenuDown, Some("Menu")),
        KeyBinding::new("enter", MenuPick, Some("Menu")),
        KeyBinding::new("escape", MenuClose, Some("Menu")),
    ]);
}

#[derive(Clone)]
pub enum Entry {
    Item {
        id: SharedString,
        label: SharedString,
        kbd: Option<SharedString>,
        icon: Option<Icon>,
        danger: bool,
        disabled: bool,
        checked: Option<bool>,
    },
    Header(SharedString),
    Sep,
}

impl Entry {
    pub fn item(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Entry::Item {
            id: id.into(),
            label: label.into(),
            kbd: None,
            icon: None,
            danger: false,
            disabled: false,
            checked: None,
        }
    }
    pub fn kbd(mut self, k: impl Into<SharedString>) -> Self {
        if let Entry::Item { kbd, .. } = &mut self {
            *kbd = Some(k.into());
        }
        self
    }
    pub fn icon(mut self, i: Icon) -> Self {
        if let Entry::Item { icon, .. } = &mut self {
            *icon = Some(i);
        }
        self
    }
    pub fn danger(mut self) -> Self {
        if let Entry::Item { danger, .. } = &mut self {
            *danger = true;
        }
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        if let Entry::Item { disabled, .. } = &mut self {
            *disabled = d;
        }
        self
    }
    pub fn checked(mut self, c: bool) -> Self {
        if let Entry::Item { checked, .. } = &mut self {
            *checked = Some(c);
        }
        self
    }
    fn pickable(&self) -> bool {
        matches!(self, Entry::Item { disabled: false, .. })
    }
}

#[derive(Debug, Clone)]
pub enum MenuEvent {
    Pick(SharedString),
    Close,
}

/// A pop-up menu: arrows or j/k move, Enter picks, Esc closes, typing jumps to the first
/// item starting with the typed letters.
pub struct Menu {
    pub entries: Vec<Entry>,
    hi: Option<usize>,
    focus: FocusHandle,
    typed: String,
    typed_at: Instant,
    pub width: f32,
}

impl EventEmitter<MenuEvent> for Menu {}
impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Menu {
    pub fn new(entries: Vec<Entry>, cx: &mut Context<Self>) -> Self {
        let hi = entries.iter().position(Entry::pickable);
        Self {
            entries,
            hi,
            focus: cx.focus_handle(),
            typed: String::new(),
            typed_at: Instant::now(),
            width: 240.0,
        }
    }
    fn step(&mut self, d: isize, cx: &mut Context<Self>) {
        let n = self.entries.len() as isize;
        if n == 0 {
            return;
        }
        let mut i = self.hi.map_or(if d > 0 { -1 } else { n }, |h| h as isize);
        for _ in 0..n {
            i = (i + d).rem_euclid(n);
            if self.entries[i as usize].pickable() {
                self.hi = Some(i as usize);
                break;
            }
        }
        cx.notify();
    }
    fn pick(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(Entry::Item { id, disabled: false, .. }) = self.entries.get(i) {
            cx.emit(MenuEvent::Pick(id.clone()));
        }
    }
    fn on_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.platform
            || k.modifiers.control
            || k.key.len() != 1
            || k.key == "j"
            || k.key == "k"
        {
            return;
        }
        if self.typed_at.elapsed() > Duration::from_millis(800) {
            self.typed.clear();
        }
        self.typed_at = Instant::now();
        self.typed.push_str(&k.key);
        let typed = self.typed.to_lowercase();
        if let Some(i) = self.entries.iter().position(|e| matches!(e, Entry::Item { label, disabled: false, .. } if label.to_lowercase().starts_with(&typed))) {
            self.hi = Some(i);
            cx.notify();
        }
    }
}

impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hi = self.hi;
        div()
            .key_context("Menu")
            .track_focus(&self.focus)
            .on_action(cx.listener(|m, _: &MenuUp, _, cx| m.step(-1, cx)))
            .on_action(cx.listener(|m, _: &MenuDown, _, cx| m.step(1, cx)))
            .on_action(cx.listener(|m, _: &MenuPick, _, cx| {
                if let Some(i) = m.hi {
                    m.pick(i, cx)
                }
            }))
            .on_action(cx.listener(|_, _: &MenuClose, _, cx| cx.emit(MenuEvent::Close)))
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(MenuEvent::Close)))
            .occlude()
            .w(px(self.width))
            .py(px(4.))
            .bg(t::bg1())
            .border_1()
            .border_color(t::c(0.42))
            .shadow_lg()
            .relative()
            .child(corners(t::acc_hi(), 6.0))
            .children(self.entries.iter().enumerate().map(|(i, e)| {
                match e {
                    Entry::Sep => div().my(px(4.)).h(px(1.)).bg(t::c(0.14)).into_any_element(),
                    Entry::Header(s) => div()
                        .px(px(10.))
                        .pt(px(6.))
                        .pb(px(2.))
                        .child(cap(s.to_uppercase(), 8.5, t::faint()))
                        .into_any_element(),
                    Entry::Item { label, kbd, icon: ic, danger, disabled, checked, .. } => {
                        let on = hi == Some(i);
                        let fg = if *disabled {
                            t::text_a(0.3)
                        } else if *danger {
                            t::alert()
                        } else if on {
                            t::acc_hi()
                        } else {
                            t::text_a(0.85)
                        };
                        div()
                            .id(("menu-item", i))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(10.))
                            .py(px(4.))
                            .when(on, |d| d.bg(t::c(0.16)))
                            .when(!*disabled, |d| d.cursor_pointer())
                            .on_hover(cx.listener(move |m, h: &bool, _, cx| {
                                if *h {
                                    m.hi = Some(i);
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |m, _, _, cx| m.pick(i, cx)))
                            .child(div().w(px(12.)).children(checked.map(|c| {
                                icon(
                                    if c { Icon::Check } else { Icon::Dot },
                                    11.0,
                                    if c { t::acc_hi() } else { t::c(0.0) },
                                )
                            })))
                            .children(ic.map(|i| icon(i, 12.0, fg)))
                            .child(div().flex_1().child(t::body(label.clone(), 12.0, fg)))
                            .children(kbd.clone().map(|k| num(k, 10.0, t::faint())))
                            .into_any_element()
                    }
                }
            }))
            .with_animation(
                "menu-open",
                Animation::new(nt_motion::FAST).with_easing(nt_motion::ease),
                |d, k| d.opacity(0.4 + 0.6 * k).mt(px(-6.0 * (1.0 - k))),
            )
    }
}

// ── toasts ──────────────────────────────────────────────────────────────────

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
                        let d = d.ml(px(40.0 * (1.0 - nt_motion::ease(kin)))).opacity(kin);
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

// ── modal ───────────────────────────────────────────────────────────────────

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
                    Animation::new(nt_motion::SLOW).with_easing(nt_motion::ease),
                    |d, k| d.opacity(0.3 + 0.7 * k).mt(px(-10.0 * (1.0 - k))),
                ),
        )
}
