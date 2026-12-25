//! Buttons: a bracketed one with a label, a square one with a glyph.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, Div, ElementId, Hsla, IntoElement, RenderOnce, SharedString, Stateful, Window,
    div, prelude::*, px,
};

use crate::controls::OnClick;
use crate::icons::{Icon, icon};
use crate::theme::{self as t, cap, num};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Normal,
    Primary,
    Danger,
    Ghost,
    /// The one thing a screen is for: filled with the accent.
    Call,
}

/// A bracketed button: `[ LABEL ]` with an optional glyph and key hint.
#[derive(IntoElement)]
pub struct Btn {
    id: ElementId,
    label: SharedString,
    tone: Tone,
    active: bool,
    disabled: bool,
    icon: Option<Icon>,
    kbd: Option<SharedString>,
    small: bool,
    color: Option<Hsla>,
    on_click: Option<OnClick>,
    tooltip: Option<SharedString>,
}

impl Btn {
    pub fn primary(mut self) -> Self {
        self.tone = Tone::Primary;
        self
    }
    /// The one thing a screen is for (Run).
    pub fn call(mut self) -> Self {
        self.tone = Tone::Call;
        self
    }
    pub fn danger(mut self) -> Self {
        self.tone = Tone::Danger;
        self
    }
    pub fn ghost(mut self) -> Self {
        self.tone = Tone::Ghost;
        self
    }
    pub fn active(mut self, a: bool) -> Self {
        self.active = a;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    pub fn kbd(mut self, k: impl Into<SharedString>) -> Self {
        self.kbd = Some(k.into());
        self
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
    pub fn color(mut self, c: Hsla) -> Self {
        self.color = Some(c);
        self
    }
    pub fn tip(mut self, s: impl Into<SharedString>) -> Self {
        self.tooltip = Some(s.into());
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Btn {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let c = self.color.unwrap_or(match self.tone {
            Tone::Danger => t::alert(),
            Tone::Call => t::mvp(),
            Tone::Normal | Tone::Primary | Tone::Ghost => t::acc(),
        });
        let filled = self.active || self.tone == Tone::Primary;
        let call = self.tone == Tone::Call && !self.disabled;
        let fg = if self.disabled {
            t::alpha(c, 0.3)
        } else if call {
            t::bg0()
        } else if filled {
            t::acc_hi()
        } else if self.tone == Tone::Danger {
            t::alert()
        } else {
            t::alpha(c, 0.85)
        };
        let border = if self.tone == Tone::Ghost {
            t::alpha(c, 0.0)
        } else {
            t::alpha(c, if filled { 0.7 } else { 0.24 })
        };
        let sz = if self.small { 9.5 } else { 10.5 };
        let on_click = self.on_click.clone();
        div()
            .id(self.id)
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(if self.small { 7. } else { 11. }))
            .py(px(if self.small { 2. } else { 4. }))
            .border_1()
            .border_color(border)
            .when(filled && !call, |d| d.bg(t::alpha(c, 0.16)))
            .when(call, |d| d.bg(c))
            .when(!self.disabled, |d| {
                d.cursor_pointer()
                    .hover(move |s| {
                        s.bg(t::alpha(
                            c,
                            if call {
                                0.85
                            } else if filled {
                                0.22
                            } else {
                                0.07
                            },
                        ))
                        .border_color(t::alpha(c, if filled { 0.85 } else { 0.5 }))
                    })
                    .active(move |s| s.bg(t::alpha(c, if call { 0.7 } else { 0.28 })))
            })
            .when_some(self.icon, |d, i| d.child(icon(i, sz + 2.0, fg)))
            .when(!self.label.is_empty(), |d| d.child(cap(self.label.to_uppercase(), sz, fg)))
            .when_some(self.kbd, |d, k| d.child(num(k, 9.0, t::faint())))
            .when_some(on_click.filter(|_| !self.disabled), |d, f| {
                d.on_click(move |e, w, cx| f(e, w, cx))
            })
            .when_some(self.tooltip, |d, tip| {
                d.tooltip(move |w, cx| crate::overlay::tooltip_view(tip.clone(), w, cx))
            })
    }
}

pub fn btn(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Btn {
    Btn {
        id: id.into(),
        label: label.into(),
        tone: Tone::Normal,
        active: false,
        disabled: false,
        icon: None,
        kbd: None,
        small: false,
        color: None,
        on_click: None,
        tooltip: None,
    }
}

/// A square glyph button.
pub fn icon_btn(id: impl Into<ElementId>, i: Icon, c: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(t::c(0.12)))
        .active(|s| s.bg(t::c(0.22)))
        .child(icon(i, 13.0, c))
}
