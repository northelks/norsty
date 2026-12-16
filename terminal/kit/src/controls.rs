//! Buttons, switches, segments, sliders, tabs, badges, chips, key hints, progress and
//! empty states (plan 3, "Input" and "Other"). Stateless: each takes its value and a
//! callback; the owner keeps the state.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClickEvent, Div, ElementId, Hsla,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, RenderOnce, SharedString,
    Stateful, Window, canvas, div, prelude::*, px, relative,
};

use crate::hud::{hline, origin, paint, vline};
use crate::icons::{Icon, icon};
use crate::theme::{self as t, Reg, cap, num};

pub type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub type OnIdx = Rc<dyn Fn(&usize, &mut Window, &mut App)>;
pub type OnF64 = Rc<dyn Fn(&f64, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Normal,
    Primary,
    Danger,
    Ghost,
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

impl Btn {
    pub fn primary(mut self) -> Self {
        self.tone = Tone::Primary;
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
            Tone::Normal | Tone::Primary | Tone::Ghost => t::acc(),
        });
        let filled = self.active || self.tone == Tone::Primary;
        let fg = if self.disabled {
            t::alpha(c, 0.3)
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
            .when(filled, |d| d.bg(t::alpha(c, 0.16)))
            .when(!self.disabled, |d| {
                d.cursor_pointer()
                    .hover(move |s| {
                        s.bg(t::alpha(c, if filled { 0.22 } else { 0.07 }))
                            .border_color(t::alpha(c, if filled { 0.85 } else { 0.5 }))
                    })
                    .active(move |s| s.bg(t::alpha(c, 0.28)))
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

/// A switch: a short track with a sliding block.
pub fn toggle(
    id: impl Into<ElementId>,
    on: bool,
    f: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let c = if on { t::acc_hi() } else { t::c(0.4) };
    div()
        .id(id)
        .w(px(30.))
        .h(px(14.))
        .flex_shrink_0()
        .border_1()
        .border_color(t::alpha(c, 0.7))
        .when(on, |d| d.bg(t::c(0.18)))
        .cursor_pointer()
        .relative()
        .child(
            div()
                .absolute()
                .top(px(2.))
                .left(px(if on { 16. } else { 2. }))
                .w(px(10.))
                .h(px(8.))
                .bg(c),
        )
        .on_click(move |_, w, cx| f(&!on, w, cx))
}

/// A check box with a label.
pub fn checkbox(
    id: impl Into<ElementId>,
    on: bool,
    label: impl Into<SharedString>,
    f: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(7.))
        .cursor_pointer()
        .child(
            div()
                .size(px(12.))
                .border_1()
                .border_color(if on { t::acc_hi() } else { t::c(0.4) })
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| d.child(icon(Icon::Check, 10.0, t::acc_hi()))),
        )
        .child(cap(label.into(), 10.0, t::text_a(0.8)))
        .on_click(move |_, w, cx| f(&!on, w, cx))
}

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

/// A slider between `lo` and `hi`; drags and clicks set the value, the wheel steps it.
pub fn slider(
    id: impl Into<ElementId>,
    v: f64,
    lo: f64,
    hi: f64,
    step: f64,
    f: impl Fn(&f64, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let geo: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let f: OnF64 = Rc::new(f);
    let k = ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
    let set = {
        let geo = geo.clone();
        move |x: Pixels| -> f64 {
            let b = geo.get();
            let u = f64::from(((x - b.origin.x) / b.size.width).clamp(0.0, 1.0));
            let raw = lo + u * (hi - lo);
            if step > 0.0 { (raw / step).round() * step } else { raw }
        }
    };
    let (f1, f2, f3, set1, set2) = (f.clone(), f.clone(), f, set.clone(), set);
    div()
        .id(id)
        .h(px(16.))
        .w_full()
        .relative()
        .cursor_pointer()
        .child({
            canvas(
                move |b, _, _| geo.set(b),
                move |b, (), w, _| {
                    let (x, y, wd, h) = origin(&b);
                    let mid = y + h / 2.0;
                    hline(w, x, x + wd, mid, 1.0, t::c(0.25));
                    hline(w, x, x + wd * k, mid - 0.5, 2.0, t::acc());
                    let kx = x + wd * k;
                    vline(w, kx - 1.0, y + 2.0, y + h - 2.0, 3.0, t::acc_hi());
                    for i in 0..=10 {
                        vline(w, x + wd * i as f32 / 10.0, mid + 3.0, mid + 5.0, 1.0, t::c(0.25));
                    }
                },
            )
            .size_full()
        })
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, w, cx| {
            f1(&set1(e.position.x), w, cx)
        })
        .on_mouse_move(move |e: &MouseMoveEvent, w, cx| {
            if e.pressed_button == Some(MouseButton::Left) {
                f2(&set2(e.position.x), w, cx)
            }
        })
        .on_scroll(move |e, w, cx| {
            let d = e.delta.pixel_delta(px(16.)).y;
            let st = if step > 0.0 { step } else { (hi - lo) / 100.0 };
            let nv = (v + if d < px(0.) { -st } else { st }).clamp(lo, hi);
            f3(&nv, w, cx)
        })
}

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
                        Animation::new(Duration::from_millis(180)).with_easing(nt_motion::ease),
                        |d, k| d.w(relative(k)),
                    )
                    .into_any_element()
            } else {
                div().h(px(2.)).into_any_element()
            })
            .on_click(move |_, w, cx| f(&i, w, cx))
    }))
}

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

/// A chip: small label with an optional leading dot; click to act.
pub fn chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    dot: Option<Hsla>,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(7.))
        .py(px(2.))
        .border_1()
        .border_color(if active { t::c(0.6) } else { t::c(0.2) })
        .when(active, |d| d.bg(t::c(0.14)))
        .cursor_pointer()
        .hover(|s| s.bg(t::c(0.08)))
        .when_some(dot, |d, c| d.child(div().size(px(5.)).rounded_full().bg(c)))
        .child(cap(label.into(), 9.5, if active { t::acc_hi() } else { t::text_a(0.75) }))
}

/// A key hint: ⌘K.
pub fn kbd(k: impl Into<SharedString>) -> Div {
    div().px(px(4.)).border_1().border_color(t::c(0.25)).child(num(k, 9.5, t::dim()))
}

/// A thin progress line; `None` runs an endless scan.
pub fn progress(v: Option<f64>, c: Hsla) -> AnyElement {
    match v {
        Some(v) => {
            let v = v.clamp(0.0, 1.0) as f32;
            paint(move |b, w, _| {
                let (x, y, wd, h) = origin(&b);
                hline(w, x, x + wd, y + h / 2.0, 1.0, t::c(0.15));
                hline(w, x, x + wd * v, y + h / 2.0 - 0.5, 2.0, c);
            })
            .w_full()
            .h(px(4.))
            .into_any_element()
        }
        None => div()
            .w_full()
            .h(px(4.))
            .relative()
            .child(div().absolute().top(px(1.)).h(px(2.)).w(relative(0.25)).bg(c))
            .with_animation("scan", Animation::new(Duration::from_millis(1200)).repeat(), |d, k| {
                d.pl(relative(k * 0.75))
            })
            .into_any_element(),
    }
}

/// An empty state: what is missing and what to do.
pub fn empty(title: impl Into<SharedString>, hint: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .py(px(24.))
        .size_full()
        .child(cap(title.into().to_uppercase(), 11.0, t::dim()))
        .child(t::body(hint.into(), 11.0, t::faint()))
}

/// A row: caption on the left, a control on the right (settings, forms).
pub fn field_row(
    label: impl Into<SharedString>,
    hint: Option<SharedString>,
    control: impl IntoElement,
    reg: Reg,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .py(px(6.))
        .border_b_1()
        .border_color(t::c(0.08))
        .child(
            div()
                .w(px(240.))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .child(t::body(label.into(), 12.0, reg.body()))
                .children(hint.map(|h| t::body(h, 10.0, t::faint()))),
        )
        .child(div().flex_1().min_w(px(0.)).flex().items_center().child(control))
}

/// A small heading in the calm register.
pub fn heading(s: impl Into<SharedString>) -> Div {
    div().pt(px(14.)).pb(px(6.)).child(cap(s.into().to_uppercase(), 11.0, t::acc_hi()))
}

/// A labelled key-value pair stacked vertically.
pub fn kv(k: impl Into<SharedString>, v: impl Into<SharedString>, c: Hsla) -> Div {
    div()
        .flex()
        .flex_col()
        .child(cap(k.into().to_uppercase(), 8.5, t::faint()))
        .child(num(v, 12.5, c))
}

/// "Where does this number come from" (provenance): a dotted underline and a tooltip.
pub fn provenance(
    id: impl Into<ElementId>,
    child: impl IntoElement,
    source: impl Into<SharedString>,
) -> Stateful<Div> {
    let source = source.into();
    div()
        .id(id)
        .border_b_1()
        .border_color(t::c(0.25))
        .child(child)
        .tooltip(move |w, cx| crate::overlay::tooltip_view(source.clone(), w, cx))
}

/// A blinking cursor block (typing effects).
pub fn caret() -> AnyElement {
    div()
        .w(px(6.))
        .h(px(11.))
        .bg(t::acc_hi())
        .with_animation("caret", Animation::new(Duration::from_millis(1000)).repeat(), |d, k| {
            d.opacity(if k < 0.5 { 1.0 } else { 0.0 })
        })
        .into_any_element()
}
