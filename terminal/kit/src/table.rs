//! A virtual table for thousands of rows (plan 3, "Table"): `uniform_list` underneath,
//! sorting by column, column resize, row pick, hover, marks, filter, CSV export, and
//! Neovim-style keys: j/k, gg/G, Ctrl-d/u, Enter, Space, y, s, /.

use std::cell::Cell as StdCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, Hsla, KeyBinding,
    MouseButton, MouseDownEvent, MouseMoveEvent, Render, ScrollStrategy, SharedString,
    UniformListScrollHandle, Window, actions, div, prelude::*, px, uniform_list,
};

use crate::hud::corners;
use crate::theme::{self as t, COND, MONO, Reg, cap};

actions!(nt_table, [Down, Up, HalfDown, HalfUp, Top, Bottom, Open, Mark, Yank, SortNext, Search]);

pub fn bind(cx: &mut App) {
    let c = Some("Table");
    cx.bind_keys([
        KeyBinding::new("j", Down, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("k", Up, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("ctrl-d", HalfDown, c),
        KeyBinding::new("ctrl-u", HalfUp, c),
        KeyBinding::new("g g", Top, c),
        KeyBinding::new("shift-g", Bottom, c),
        KeyBinding::new("enter", Open, c),
        KeyBinding::new("space", Mark, c),
        KeyBinding::new("y", Yank, c),
        KeyBinding::new("s", SortNext, c),
        KeyBinding::new("/", Search, c),
    ]);
}

#[derive(Debug, Clone)]
pub struct Column {
    pub title: SharedString,
    pub width: f32,
    pub left: bool,
}

impl Column {
    pub fn new(title: impl Into<SharedString>, width: f32) -> Self {
        Self { title: title.into(), width, left: false }
    }
    pub fn left(mut self) -> Self {
        self.left = true;
        self
    }
}

/// One cell: what it shows, how it sorts, its colour.
#[derive(Debug, Clone)]
pub struct Cell {
    pub text: SharedString,
    pub sort: Sort,
    pub color: Option<Hsla>,
    pub mono: bool,
}

#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub enum Sort {
    N(f64),
    S(SharedString),
}

impl Cell {
    pub fn s(t: impl Into<SharedString>) -> Self {
        let t: SharedString = t.into();
        Self { sort: Sort::S(t.to_lowercase().into()), text: t, color: None, mono: false }
    }
    pub fn m(t: impl Into<SharedString>) -> Self {
        Self { mono: true, ..Self::s(t) }
    }
    pub fn n(v: f64, text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), sort: Sort::N(v), color: None, mono: true }
    }
    pub fn c(mut self, c: Hsla) -> Self {
        self.color = Some(c);
        self
    }
}

#[derive(Debug, Clone)]
pub enum TableEvent {
    /// Enter or double-click: the row's index in the source rows.
    Open(usize),
    Pick(usize),
    Search,
}

pub struct Table {
    pub cols: Vec<Column>,
    rows: Vec<Vec<Cell>>,
    /// Indices into `rows`, sorted and filtered.
    view: Vec<usize>,
    sort: Option<(usize, bool)>,
    filter: String,
    pub picked: Option<usize>,
    pub marked: Vec<usize>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    pub reg: Reg,
    resize: Option<(usize, f32, f32)>,
    last_click: (usize, Instant),
    id: SharedString,
    pub row_h: f32,
    height: Rc<StdCell<f32>>,
}

impl EventEmitter<TableEvent> for Table {}
impl Focusable for Table {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Table {
    pub fn new(
        id: impl Into<SharedString>,
        cols: Vec<Column>,
        reg: Reg,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            cols,
            rows: Vec::new(),
            view: Vec::new(),
            sort: None,
            filter: String::new(),
            picked: None,
            marked: Vec::new(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            reg,
            resize: None,
            last_click: (usize::MAX, Instant::now()),
            id: id.into(),
            row_h: reg.row_h(),
            height: Rc::new(StdCell::new(400.0)),
        }
    }

    pub fn rows(&self) -> &[Vec<Cell>] {
        &self.rows
    }

    pub fn len(&self) -> usize {
        self.view.len()
    }
    pub fn is_empty(&self) -> bool {
        self.view.is_empty()
    }

    pub fn sort_by(&mut self, col: usize, cx: &mut Context<Self>) {
        self.sort = match self.sort {
            Some((c, asc)) if c == col => Some((c, !asc)),
            _ => Some((col, false)),
        };
        self.rebuild();
        cx.notify();
    }

    fn rebuild(&mut self) {
        let f = &self.filter;
        self.view = (0..self.rows.len())
            .filter(|&i| {
                f.is_empty()
                    || self.rows[i].iter().any(|c| c.text.to_lowercase().contains(f.as_str()))
            })
            .collect();
        if let Some((c, asc)) = self.sort {
            let rows = &self.rows;
            self.view.sort_by(|&a, &b| {
                let o = rows[a]
                    .get(c)
                    .map(|x| &x.sort)
                    .partial_cmp(&rows[b].get(c).map(|x| &x.sort))
                    .unwrap_or(std::cmp::Ordering::Equal);
                if asc { o } else { o.reverse() }
            });
        }
    }

    fn pos(&self) -> Option<usize> {
        self.picked.and_then(|p| self.view.iter().position(|&v| v == p))
    }

    fn go(&mut self, vi: isize, cx: &mut Context<Self>) {
        if self.view.is_empty() {
            return;
        }
        let vi = vi.clamp(0, self.view.len() as isize - 1) as usize;
        self.picked = Some(self.view[vi]);
        self.scroll.scroll_to_item(vi, ScrollStrategy::Center);
        cx.emit(TableEvent::Pick(self.view[vi]));
        cx.notify();
    }

    fn page(&self) -> isize {
        ((self.height.get() / self.row_h) / 2.0).max(1.0) as isize
    }

    fn on_mouse_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((c, x0, w0)) = self.resize {
            if e.pressed_button != Some(MouseButton::Left) {
                self.resize = None;
                return;
            }
            self.cols[c].width = (w0 + f32::from(e.position.x) - x0).max(30.0);
            cx.notify();
        }
    }

    fn row_el(&self, vi: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let ri = self.view[vi];
        let on = self.picked == Some(ri);
        let marked = self.marked.contains(&ri);
        let body = self.reg.body();
        let sz = if self.reg == Reg::Calm { 11.5 } else { 11.0 };
        div()
            .id(("row", vi))
            .h(px(self.row_h))
            .flex()
            .items_center()
            .px(px(6.))
            .border_1()
            .border_color(if on { t::c(0.5) } else { t::c(0.0) })
            .when(on, |d| d.bg(t::c(0.12)))
            .when(marked && !on, |d| d.bg(t::c(0.07)))
            .when(!on, |d| d.hover(|s| s.bg(t::c(0.05))))
            .when(vi % 2 == 1 && self.reg == Reg::Calm && !on, |d| d.bg(t::c(0.025)))
            .cursor_pointer()
            .on_click(cx.listener(move |tb, _, w, cx| {
                w.focus(&tb.focus, cx);
                let dbl =
                    tb.last_click.0 == ri && tb.last_click.1.elapsed() < Duration::from_millis(350);
                tb.last_click = (ri, Instant::now());
                tb.picked = Some(ri);
                cx.emit(if dbl { TableEvent::Open(ri) } else { TableEvent::Pick(ri) });
                cx.notify();
            }))
            .children(self.cols.iter().zip(&self.rows[ri]).map(|(col, c)| {
                let color = c.color.unwrap_or(body);
                let s = sz * t::scale();
                div()
                    .w(px(col.width))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .px(px(4.))
                    .flex()
                    .when(!col.left, |d| d.justify_end())
                    .child(
                        div()
                            .font_family(if c.mono { MONO } else { COND })
                            .when(!c.mono, |d| d.font_weight(gpui::FontWeight::MEDIUM))
                            .text_size(px(if c.mono { s } else { s * 1.1 }))
                            .text_color(color)
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(c.text.clone()),
                    )
            }))
    }
}

impl Render for Table {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(w);
        let n = self.view.len();
        let height = self.height.clone();
        div()
            .key_context("Table")
            .track_focus(&self.focus)
            .on_action(
                cx.listener(|tb, _: &Down, _, cx| {
                    tb.go(tb.pos().map_or(0, |p| p as isize + 1), cx)
                }),
            )
            .on_action(
                cx.listener(|tb, _: &Up, _, cx| tb.go(tb.pos().map_or(0, |p| p as isize - 1), cx)),
            )
            .on_action(cx.listener(|tb, _: &HalfDown, _, cx| {
                let p = tb.page();
                tb.go(tb.pos().map_or(0, |x| x as isize + p), cx)
            }))
            .on_action(cx.listener(|tb, _: &HalfUp, _, cx| {
                let p = tb.page();
                tb.go(tb.pos().map_or(0, |x| x as isize - p), cx)
            }))
            .on_action(cx.listener(|tb, _: &Top, _, cx| tb.go(0, cx)))
            .on_action(cx.listener(|tb, _: &Bottom, _, cx| tb.go(tb.view.len() as isize - 1, cx)))
            .on_action(cx.listener(|tb, _: &Open, _, cx| {
                if let Some(p) = tb.picked {
                    cx.emit(TableEvent::Open(p))
                }
            }))
            .on_action(cx.listener(|tb, _: &Mark, _, cx| {
                if let Some(p) = tb.picked {
                    if let Some(i) = tb.marked.iter().position(|&m| m == p) {
                        tb.marked.remove(i);
                    } else {
                        tb.marked.push(p);
                    }
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|tb, _: &Yank, _, cx| {
                if let Some(p) = tb.picked {
                    let line = tb.rows[p]
                        .iter()
                        .map(|c| c.text.to_string())
                        .collect::<Vec<_>>()
                        .join("\t");
                    cx.write_to_clipboard(ClipboardItem::new_string(line));
                }
            }))
            .on_action(cx.listener(|tb, _: &SortNext, _, cx| {
                let next = tb.sort.map_or(0, |(c, _)| (c + 1) % tb.cols.len().max(1));
                tb.sort_by(next, cx)
            }))
            .on_action(cx.listener(|_, _: &Search, _, cx| cx.emit(TableEvent::Search)))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(|tb, _, _, _| tb.resize = None))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_h(px(0.))
            .when(focused && self.reg == Reg::Hud, |d| d.child(corners(t::c(0.6), 7.0)))
            .child(
                div().flex().px(px(6.)).pb(px(4.)).border_b_1().border_color(t::c(0.14)).children(
                    self.cols.iter().enumerate().map(|(i, col)| {
                        let arrow = match self.sort {
                            Some((c, true)) if c == i => " ▲",
                            Some((c, false)) if c == i => " ▼",
                            _ => "",
                        };
                        let w0 = col.width;
                        div()
                            .id(("col", i))
                            .w(px(col.width))
                            .flex_shrink_0()
                            .relative()
                            .px(px(4.))
                            .flex()
                            .when(!col.left, |d| d.justify_end())
                            .cursor_pointer()
                            .hover(|s| s.bg(t::c(0.05)))
                            .on_click(cx.listener(move |tb, _, _, cx| tb.sort_by(i, cx)))
                            .child(cap(
                                format!("{}{arrow}", col.title.to_uppercase()),
                                9.0,
                                if arrow.is_empty() { t::dim() } else { t::acc_hi() },
                            ))
                            .child(
                                div()
                                    .id(("col-edge", i))
                                    .absolute()
                                    .right(px(-3.))
                                    .top_0()
                                    .bottom_0()
                                    .w(px(6.))
                                    .cursor_ew_resize()
                                    .hover(|s| s.bg(t::c(0.3)))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |tb, e: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            tb.resize = Some((i, f32::from(e.position.x), w0));
                                        }),
                                    ),
                            )
                    }),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .child(
                        gpui::canvas(
                            move |b, _, _| height.set(f32::from(b.size.height)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(
                        uniform_list(
                            self.id.clone(),
                            n,
                            cx.processor(|tb, r: Range<usize>, _, cx| {
                                r.map(|i| tb.row_el(i, cx).into_any_element()).collect()
                            }),
                        )
                        .track_scroll(&self.scroll)
                        .size_full(),
                    ),
            )
    }
}
