//! A menu with keyboard moves and type-to-jump.

use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, App, Context, EventEmitter, FocusHandle, Focusable, IntoElement,
    KeyBinding, KeyDownEvent, Render, SharedString, Window, actions, div, prelude::*, px,
};

use crate::icons::{Icon, icon};
use crate::layout::corners;
use crate::theme::{self as t, cap, num};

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
                Animation::new(crate::motion::FAST).with_easing(crate::motion::ease),
                |d, k| d.opacity(0.4 + 0.6 * k).mt(px(-6.0 * (1.0 - k))),
            )
    }
}
