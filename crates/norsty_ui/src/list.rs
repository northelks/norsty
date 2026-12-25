//! A list of rows under named columns. It keeps nothing: the owner gives the rows and knows
//! which one is picked. For the hundreds of rows a screen shows, not for thousands.

use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, Hsla, SharedString, Window, div, prelude::*, px,
};

use crate::controls::OnClick;
use crate::theme::{self as t, cap, num};

/// A column: its name (none when empty) and its width; without one it takes the rest.
#[derive(Debug, Clone)]
pub struct Col {
    name: SharedString,
    width: Option<f32>,
}

pub fn col(name: impl Into<SharedString>, width: f32) -> Col {
    Col { name: name.into(), width: Some(width) }
}

/// The column that takes the rest of the width.
pub fn rest(name: impl Into<SharedString>) -> Col {
    Col { name: name.into(), width: None }
}

/// A figure or a word in a row.
pub fn cell(text: impl Into<SharedString>, c: Hsla) -> AnyElement {
    num(text, 11.0, c).into_any_element()
}

/// A row: a cell a column.
pub struct Row {
    cells: Vec<AnyElement>,
    picked: bool,
    on_click: Option<(ElementId, OnClick)>,
}

pub fn row(cells: impl IntoIterator<Item = AnyElement>) -> Row {
    Row { cells: cells.into_iter().collect(), picked: false, on_click: None }
}

impl Row {
    pub fn picked(mut self, on: bool) -> Self {
        self.picked = on;
        self
    }

    pub fn on_click(
        mut self,
        id: impl Into<ElementId>,
        f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some((id.into(), std::rc::Rc::new(f)));
        self
    }
}

fn place(width: Option<f32>, el: impl IntoElement) -> Div {
    let d = div().overflow_hidden().child(el);
    match width {
        Some(w) => d.w(px(w)).flex_shrink_0(),
        None => d.flex_1().min_w(px(0.)),
    }
}

fn line(colour: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .py(px(if t::dense() { 1. } else { 3. }))
        .border_b_1()
        .border_color(colour)
}

pub fn list(cols: &[Col], rows: impl IntoIterator<Item = Row>) -> Div {
    let named = cols.iter().any(|c| !c.name.is_empty());
    let widths: Vec<Option<f32>> = cols.iter().map(|c| c.width).collect();
    let head = named.then(|| {
        line(t::c(0.14)).children(
            cols.iter().map(|c| place(c.width, cap(c.name.to_uppercase(), 9.0, t::dim()))),
        )
    });
    div().flex().flex_col().children(head).children(rows.into_iter().map(move |r| {
        let cells = r.cells.into_iter().zip(&widths).map(|(el, w)| place(*w, el));
        let body = line(t::c(0.05)).when(r.picked, |d| d.bg(t::c(0.12))).children(cells);
        match r.on_click {
            Some((id, f)) => body
                .id(id)
                .cursor_pointer()
                .hover(|d| d.bg(t::c(0.06)))
                .on_click(move |e, w, cx| f(e, w, cx))
                .into_any_element(),
            None => body.into_any_element(),
        }
    }))
}
