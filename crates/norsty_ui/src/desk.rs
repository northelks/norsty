//! The desktop's window manager (plan 3, windows of the first and second kind): floating
//! windows inside the main window, dragged by a HUD title bar, resized from the edges,
//! snapped to the area's edges and to each other, raised on click and closed (only a close
//! button since 2026-12-01); never torn off into an OS window (2026-11-30).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyView, App, Bounds, Context, EventEmitter, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, SharedString, Window, canvas,
    div, prelude::*, px,
};

use crate::controls::icon_btn;
use crate::draw::{hline, origin, paint, vline};
use crate::icons::{Icon, icon};
use crate::theme::{self as t, cap};

const SNAP: f32 = 12.0;
const HEAD: f32 = 28.0;
const MIN_W: f32 = 260.0;
const MIN_H: f32 = 160.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub struct DeskWin {
    pub key: SharedString,
    pub title: SharedString,
    pub code: SharedString,
    pub icon: Icon,
    pub view: AnyView,
    pub rect: Rect,
    pub z: u32,
    /// Bumped on every open, so the switch-on animation plays again.
    pub epoch: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
}

#[derive(Debug, Clone)]
enum Drag {
    Move { key: SharedString, dx: f32, dy: f32 },
    Resize { key: SharedString, edge: Edge, start: Rect, mx: f32, my: f32 },
}

#[derive(Debug, Clone)]
pub enum DeskEvent {
    Closed(SharedString),
    /// A window moved, resized, or changed state: the owner may persist rects.
    Changed,
    Focused(SharedString),
}

pub struct Desk {
    pub wins: Vec<DeskWin>,
    z: u32,
    epoch: u64,
    drag: Option<Drag>,
    area: Rc<Cell<Bounds<Pixels>>>,
}

impl EventEmitter<DeskEvent> for Desk {}

impl Default for Desk {
    fn default() -> Self {
        Self::new()
    }
}

impl Desk {
    pub fn new() -> Self {
        Self { wins: Vec::new(), z: 0, epoch: 0, drag: None, area: Rc::default() }
    }

    /// Where the desk's area starts in the window, in points (window rects are relative to it).
    pub fn area_origin(&self) -> (f32, f32) {
        let a = self.area.get();
        (f32::from(a.origin.x), f32::from(a.origin.y))
    }

    pub fn is_open(&self, key: &str) -> bool {
        self.wins.iter().any(|w| w.key == key)
    }

    pub fn top(&self) -> Option<SharedString> {
        self.wins.iter().max_by_key(|w| w.z).map(|w| w.key.clone())
    }

    pub fn keys(&self) -> Vec<SharedString> {
        self.wins.iter().map(|w| w.key.clone()).collect()
    }

    /// Open (or raise) a window. `rect` is where it goes if it was not open yet.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        key: impl Into<SharedString>,
        title: impl Into<SharedString>,
        code: impl Into<SharedString>,
        ic: Icon,
        view: AnyView,
        rect: Option<Rect>,
        cx: &mut Context<Self>,
    ) {
        let key = key.into();
        self.z += 1;
        if let Some(w) = self.wins.iter_mut().find(|w| w.key == key) {
            w.z = self.z;
            cx.notify();
            return;
        }
        self.epoch += 1;
        let area = self.area.get();
        let (aw, ah) =
            (f32::from(area.size.width).max(900.0), f32::from(area.size.height).max(600.0));
        let n = self.wins.len() as f32;
        let rect = rect.unwrap_or(Rect {
            x: 60.0 + n * 26.0,
            y: 40.0 + n * 22.0,
            w: (aw * 0.46).max(520.0),
            h: (ah * 0.62).max(380.0),
        });
        self.wins.push(DeskWin {
            key: key.clone(),
            title: title.into(),
            code: code.into(),
            icon: ic,
            view,
            rect,
            z: self.z,
            epoch: self.epoch,
        });
        cx.emit(DeskEvent::Focused(key));
        cx.notify();
    }

    pub fn toggle(
        &mut self,
        key: &str,
        open: impl FnOnce(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        if self.top().as_ref().map(|k| k.as_ref()) == Some(key) {
            self.close(key, cx);
        } else {
            open(self, cx);
        }
    }

    pub fn raise(&mut self, key: &str, cx: &mut Context<Self>) {
        self.z += 1;
        if let Some(w) = self.wins.iter_mut().find(|w| w.key == key) {
            w.z = self.z;
        }
        cx.emit(DeskEvent::Focused(key.to_string().into()));
        cx.notify();
    }

    pub fn close(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(i) = self.wins.iter().position(|w| w.key == key) {
            let w = self.wins.remove(i);
            cx.emit(DeskEvent::Closed(w.key));
            cx.emit(DeskEvent::Changed);
            cx.notify();
        }
    }

    /// Esc: close the top window.
    pub fn close_top(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(k) = self.top() {
            self.close(&k, cx);
            true
        } else {
            false
        }
    }

    /// ⌘`: raise the next window in z order.
    pub fn cycle(&mut self, cx: &mut Context<Self>) {
        let mut v: Vec<_> = self.wins.iter().map(|w| (w.z, w.key.clone())).collect();
        v.sort();
        if let Some((_, k)) = v.first().cloned() {
            self.raise(&k, cx);
        }
    }

    /// ⌘⇧←/→/↑/↓: stick the top window to a half of the area.
    pub fn snap_top(&mut self, dir: &str, cx: &mut Context<Self>) {
        let a = self.area.get();
        let (aw, ah) = (f32::from(a.size.width), f32::from(a.size.height));
        let Some(k) = self.top() else { return };
        if let Some(w) = self.wins.iter_mut().find(|w| w.key == k) {
            w.rect = match dir {
                "left" => Rect { x: 0.0, y: 0.0, w: aw / 2.0, h: ah },
                "right" => Rect { x: aw / 2.0, y: 0.0, w: aw / 2.0, h: ah },
                "up" => Rect { x: 0.0, y: 0.0, w: aw, h: ah / 2.0 },
                _ => Rect { x: 0.0, y: ah / 2.0, w: aw, h: ah / 2.0 },
            };
        }
        cx.emit(DeskEvent::Changed);
        cx.notify();
    }

    fn on_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.drag.clone() else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.end_drag(cx);
            return;
        }
        let a = self.area.get();
        let (mx, my) = (f32::from(e.position.x - a.origin.x), f32::from(e.position.y - a.origin.y));
        let (aw, ah) = (f32::from(a.size.width), f32::from(a.size.height));
        let others: Vec<Rect> = self.wins.iter().map(|w| w.rect).collect();
        match d {
            Drag::Move { key, dx, dy } => {
                if let Some(w) = self.wins.iter_mut().find(|w| w.key == key) {
                    let mut x = (mx - dx).clamp(-w.rect.w + 80.0, aw - 80.0);
                    let mut y = (my - dy).clamp(0.0, ah - HEAD);
                    // Stick to the area's edges and to the other windows' edges.
                    let xs: Vec<f32> = [0.0, aw]
                        .into_iter()
                        .chain(
                            others.iter().filter(|o| **o != w.rect).flat_map(|o| [o.x, o.x + o.w]),
                        )
                        .collect();
                    let ys: Vec<f32> = [0.0, ah]
                        .into_iter()
                        .chain(
                            others.iter().filter(|o| **o != w.rect).flat_map(|o| [o.y, o.y + o.h]),
                        )
                        .collect();
                    for e in &xs {
                        if (x - e).abs() < SNAP {
                            x = *e;
                        } else if (x + w.rect.w - e).abs() < SNAP {
                            x = e - w.rect.w;
                        }
                    }
                    for e in &ys {
                        if (y - e).abs() < SNAP {
                            y = *e;
                        } else if (y + w.rect.h - e).abs() < SNAP {
                            y = e - w.rect.h;
                        }
                    }
                    w.rect.x = x;
                    w.rect.y = y;
                }
            }
            Drag::Resize { key, edge, start, mx: sx, my: sy } => {
                let (ddx, ddy) = (mx - sx, my - sy);
                if let Some(w) = self.wins.iter_mut().find(|w| w.key == key) {
                    let mut r = start;
                    if matches!(edge, Edge::E | Edge::NE | Edge::SE) {
                        r.w = (start.w + ddx).max(MIN_W);
                    }
                    if matches!(edge, Edge::S | Edge::SE | Edge::SW) {
                        r.h = (start.h + ddy).max(MIN_H);
                    }
                    if matches!(edge, Edge::W | Edge::NW | Edge::SW) {
                        let nw = (start.w - ddx).max(MIN_W);
                        r.x = start.x + start.w - nw;
                        r.w = nw;
                    }
                    if matches!(edge, Edge::N | Edge::NE | Edge::NW) {
                        let nh = (start.h - ddy).max(MIN_H);
                        r.y = start.y + start.h - nh;
                        r.h = nh;
                    }
                    w.rect = r;
                }
            }
        }
        cx.notify();
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.emit(DeskEvent::Changed);
            cx.notify();
        }
    }

    fn start_move(&mut self, key: SharedString, e: &MouseDownEvent, cx: &mut Context<Self>) {
        let a = self.area.get();
        if let Some(w) = self.wins.iter().find(|w| w.key == key) {
            let (mx, my) =
                (f32::from(e.position.x - a.origin.x), f32::from(e.position.y - a.origin.y));
            self.drag = Some(Drag::Move { key: key.clone(), dx: mx - w.rect.x, dy: my - w.rect.y });
        }
        self.raise(&key, cx);
    }

    fn start_resize(
        &mut self,
        key: SharedString,
        edge: Edge,
        e: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let a = self.area.get();
        if let Some(w) = self.wins.iter().find(|w| w.key == key) {
            let (mx, my) =
                (f32::from(e.position.x - a.origin.x), f32::from(e.position.y - a.origin.y));
            self.drag = Some(Drag::Resize { key: key.clone(), edge, start: w.rect, mx, my });
        }
        self.raise(&key, cx);
    }
}

impl Render for Desk {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = self.area.clone();
        let top = self.top();
        let mut order: Vec<usize> = (0..self.wins.len()).collect();
        order.sort_by_key(|&i| self.wins[i].z);
        let dragging = self.drag.is_some();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(canvas(move |b, _, _| area.set(b), |_, _, _, _| {}).absolute().size_full())
            .when(dragging, |d| {
                d.occlude().on_mouse_move(cx.listener(Self::on_move)).on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|d, _: &MouseUpEvent, _, cx| d.end_drag(cx)),
                )
            })
            .children(order.into_iter().map(|i| {
                let w = &self.wins[i];
                let key = w.key.clone();
                let is_top = top.as_ref() == Some(&key);
                let r = w.rect;
                let (k1, k5, k6) = (key.clone(), key.clone(), key.clone());
                let this = cx.entity().downgrade();
                let edge = move |e: Edge, k: SharedString, _: &mut Context<Self>| {
                    let this = this.clone();
                    move |ev: &MouseDownEvent, _: &mut Window, cx: &mut App| {
                        let _ = this.update(cx, |d, cx| d.start_resize(k.clone(), e, ev, cx));
                    }
                };
                let line_c = if is_top { t::c(0.55) } else { t::c(0.28) };
                div()
                    .id(SharedString::from(format!("win-{key}")))
                    .absolute()
                    .left(px(r.x))
                    .top(px(r.y))
                    .w(px(r.w))
                    .h(px(r.h))
                    .bg(t::bg0())
                    .occlude()
                    .flex()
                    .flex_col()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |d, _, _, cx| {
                            if d.top().as_ref() != Some(&k6) {
                                d.raise(&k6, cx)
                            }
                        }),
                    )
                    .child(
                        // Title bar: drag to move; only close (no minimise or maximise, 2026-12-01).
                        div()
                            .id(SharedString::from(format!("head-{key}")))
                            .h(px(HEAD))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(10.))
                            .bg(if is_top { t::c(0.07) } else { t::c(0.03) })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |d, e: &MouseDownEvent, _, cx| {
                                    d.start_move(k1.clone(), e, cx);
                                }),
                            )
                            .child(icon(w.icon, 12.0, if is_top { t::acc_hi() } else { t::dim() }))
                            .child(cap(
                                w.title.to_uppercase(),
                                11.0,
                                if is_top { t::text_a(0.9) } else { t::text_a(0.6) },
                            ))
                            .child(cap(w.code.to_uppercase(), 8.5, t::alpha(t::alert(), 0.8)))
                            .child(div().flex_1())
                            .child(
                                icon_btn(
                                    SharedString::from(format!("cls-{key}")),
                                    Icon::Close,
                                    t::dim(),
                                )
                                .on_click(cx.listener(move |d, _, _, cx| d.close(&k5, cx))),
                            ),
                    )
                    .child(div().flex_1().min_h(px(0.)).overflow_hidden().child(w.view.clone()))
                    // Frame and corners.
                    .child(
                        paint(move |b, w, _| {
                            let (x, y, wd, h) = origin(&b);
                            let c = line_c;
                            let f = t::alpha(c, c.a * 0.45);
                            hline(w, x, x + wd, y, 1.0, f);
                            hline(w, x, x + wd, y + h - 1.0, 1.0, f);
                            vline(w, x, y, y + h, 1.0, f);
                            vline(w, x + wd - 1.0, y, y + h, 1.0, f);
                            hline(w, x, x + wd, y + HEAD, 1.0, t::c(0.12));
                            let l = 14.0;
                            for (cx, cy, dx, dy) in [
                                (x, y, 1.0, 1.0),
                                (x + wd - 1.0, y, -1.0, 1.0),
                                (x, y + h - 1.0, 1.0, -1.0),
                                (x + wd - 1.0, y + h - 1.0, -1.0, -1.0),
                            ] {
                                hline(w, cx, cx + l * dx, cy, 1.5, c);
                                vline(w, cx, cy, cy + l * dy, 1.5, c);
                            }
                        })
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    // The frame draws itself on open (`frame_draw` in Flutter): the edges run
                    // from two opposite corners in the accent, then settle to the frame.
                    .child(div().absolute().top_0().left_0().size_full().with_animation(
                        ("win-frame", w.epoch),
                        Animation::new(Duration::from_millis(520)).with_easing(crate::motion::ease),
                        |d, k| {
                            d.child(
                                paint(move |b, w, _| {
                                    let (x, y, wd, h) = origin(&b);
                                    let run = (k / 0.7).min(1.0);
                                    let fade = if k < 0.7 { 1.0 } else { 1.0 - (k - 0.7) / 0.3 };
                                    let c = t::alpha(t::acc_hi(), 0.9 * fade);
                                    hline(w, x, x + wd * run, y, 1.5, c);
                                    vline(w, x, y, y + h * run, 1.5, c);
                                    hline(w, x + wd * (1.0 - run), x + wd, y + h - 1.0, 1.5, c);
                                    vline(w, x + wd - 1.0, y + h * (1.0 - run), y + h, 1.5, c);
                                })
                                .size_full(),
                            )
                        },
                    ))
                    // Resize handles on every edge and corner.
                    .map(|d| {
                        d.child(
                            div()
                                .absolute()
                                .top_0()
                                .left(px(8.))
                                .right(px(8.))
                                .h(px(4.))
                                .cursor_ns_resize()
                                .on_mouse_down(MouseButton::Left, edge(Edge::N, key.clone(), cx)),
                        )
                        .child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left(px(8.))
                                .right(px(8.))
                                .h(px(5.))
                                .cursor_ns_resize()
                                .on_mouse_down(MouseButton::Left, edge(Edge::S, key.clone(), cx)),
                        )
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top(px(8.))
                                .bottom(px(8.))
                                .w(px(5.))
                                .cursor_ew_resize()
                                .on_mouse_down(MouseButton::Left, edge(Edge::W, key.clone(), cx)),
                        )
                        .child(
                            div()
                                .absolute()
                                .right_0()
                                .top(px(8.))
                                .bottom(px(8.))
                                .w(px(5.))
                                .cursor_ew_resize()
                                .on_mouse_down(MouseButton::Left, edge(Edge::E, key.clone(), cx)),
                        )
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size(px(8.))
                                .cursor_nwse_resize()
                                .on_mouse_down(MouseButton::Left, edge(Edge::NW, key.clone(), cx)),
                        )
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .right_0()
                                .size(px(8.))
                                .cursor_nesw_resize()
                                .on_mouse_down(MouseButton::Left, edge(Edge::NE, key.clone(), cx)),
                        )
                        .child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .size(px(8.))
                                .cursor_nesw_resize()
                                .on_mouse_down(MouseButton::Left, edge(Edge::SW, key.clone(), cx)),
                        )
                        .child(
                            div()
                                .absolute()
                                .bottom_0()
                                .right_0()
                                .size(px(10.))
                                .cursor_nwse_resize()
                                .on_mouse_down(MouseButton::Left, edge(Edge::SE, key.clone(), cx)),
                        )
                    })
                    // Switch-on: corners converge from the centre, then the content shows.
                    .with_animation(
                        ("win-open", w.epoch),
                        Animation::new(Duration::from_millis(260)).with_easing(crate::motion::ease),
                        |d, k| d.opacity((k * 1.6).min(1.0)),
                    )
            }))
    }
}

/// Unused import guard for `App` in signatures above.
#[allow(dead_code)]
fn _app(_: &App) {}
