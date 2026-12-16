//! Price levels on a chart (a port of `marks.dart`): a position's open, stop and target,
//! an order's entry with its loss and profit, the options' expected move, an agent's
//! level. Each has a tag at the right end of the plot; tags never overlap each other or
//! the last price's tag, a tag pushed off its line gets a short leader, and a level off
//! the plot gets an arrow at the top or bottom edge. Resting on a tag shows the level's
//! details; a click on it runs its action (a click on an arrow scrolls the prices to it).

use gpui::{App, Hsla, Window};
use nt_kit::hud::{Label, dashed, hline, poly, rect, vline};
use nt_kit::theme::{self as t, MONO};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelStyle {
    /// A position's open, stop and target.
    Solid,
    /// An order's entry.
    Dashed,
    /// An order's bracket (loss, profit).
    Thin,
}

/// What a click on a level's tag opens.
#[derive(Debug, Clone, PartialEq)]
pub enum LevelTap {
    None,
    /// A position: (symbol, venue).
    Position(String),
    /// An order by id.
    Order(String),
    /// The options' expected move.
    Move,
    /// An agent's advice by index.
    Advice(usize),
}

#[derive(Debug, Clone)]
pub struct Level {
    pub price: f64,
    pub label: String,
    pub color: Hsla,
    pub style: LevelStyle,
    /// Lines shown while the pointer rests on the tag; the first is the heading.
    pub detail: Vec<String>,
    pub tap: LevelTap,
    /// Where the line starts (epoch seconds); None runs across the whole plot.
    pub from: Option<i64>,
}

impl Level {
    pub fn new(price: f64, label: impl Into<String>, color: Hsla) -> Self {
        Self {
            price,
            label: label.into(),
            color,
            style: LevelStyle::Dashed,
            detail: Vec::new(),
            tap: LevelTap::None,
            from: None,
        }
    }
    pub fn style(mut self, s: LevelStyle) -> Self {
        self.style = s;
        self
    }
    pub fn detail(mut self, d: Vec<String>) -> Self {
        self.detail = d;
        self
    }
    pub fn tap(mut self, t: LevelTap) -> Self {
        self.tap = t;
        self
    }
}

/// A tag as painted: its box, the level's index and where its line is (-1 above the plot,
/// 1 below it, 0 on it).
#[derive(Debug, Clone, Copy)]
pub struct LevelHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub idx: usize,
    pub off: i8,
}

impl LevelHit {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x - 2.0
            && x <= self.x + self.w + 2.0
            && y >= self.y - 2.0
            && y <= self.y + self.h + 2.0
    }
}

/// The plot a set of levels is drawn in.
pub struct Plot<'a> {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    pub y_of: &'a dyn Fn(f64) -> f32,
    /// x where a level that starts at a time begins (None: the left edge).
    pub x_from: &'a dyn Fn(i64) -> Option<f32>,
}

/// Draws the levels and their tags; returns the tags' boxes for the mouse.
pub fn draw_levels(
    w: &mut Window,
    cx: &mut App,
    levels: &[Level],
    p: &Plot,
    avoid_y: Option<f32>,
    hovered: Option<usize>,
) -> Vec<LevelHit> {
    let fs = 10.0;
    let mut items: Vec<(usize, f32, i8, Label)> = Vec::new();
    for (i, l) in levels.iter().enumerate() {
        if !(l.price > 0.0) || !l.price.is_finite() {
            continue;
        }
        let y = (p.y_of)(l.price);
        let off: i8 = if y < p.top + 2.0 {
            -1
        } else if y > p.bottom - 2.0 {
            1
        } else {
            0
        };
        let hot = hovered == Some(i);
        if off == 0 {
            let x0 = l.from.and_then(|f| (p.x_from)(f)).unwrap_or(p.left).max(p.left);
            let a = match l.style {
                LevelStyle::Thin => 0.45,
                LevelStyle::Solid | LevelStyle::Dashed => 0.75,
            } * if hot { 1.3 } else { 1.0 };
            let c = t::alpha(l.color, (l.color.a * a).min(1.0));
            match l.style {
                LevelStyle::Solid => hline(w, x0, p.right, y, if hot { 1.6 } else { 1.1 }, c),
                LevelStyle::Dashed => dashed(w, (x0, y), (p.right, y), 1.0, c),
                LevelStyle::Thin => dotted(w, x0, p.right, y, c),
            }
        }
        // Off the edge the tag gets an arrow, unless its label already starts with one.
        let marked = l.label.starts_with('▲') || l.label.starts_with('▼');
        let text = match off {
            -1 if !marked => format!("▲ {}", l.label),
            1 if !marked => format!("▼ {}", l.label),
            _ => l.label.clone(),
        };
        let lab = Label::new(w, text, fs, l.color, MONO);
        let at = match off {
            -1 => p.top + 10.0,
            1 => p.bottom - 10.0,
            _ => y,
        };
        items.push((i, at, off, lab));
    }
    items.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut hits = Vec::new();
    let mut floor = p.top + 1.0;
    for (i, y, off, lab) in items {
        let h = 15.0;
        let mut top = floor.max(y - h / 2.0);
        if let Some(ay) = avoid_y {
            if top < ay + 10.0 && top + h > ay - 10.0 {
                top = if y < ay { floor.max(ay - 10.0 - h) } else { ay + 10.0 };
                if top < floor {
                    top = ay + 10.0;
                }
            }
        }
        top = top.min(p.bottom - h - 1.0);
        let wd = lab.width() + 10.0;
        let x = p.right - wd - 6.0;
        let l = &levels[i];
        if off == 0 && (top + h / 2.0 - y).abs() > 3.0 {
            poly(w, &[(x - 1.0, top + h / 2.0), (x - 8.0, y)], 1.0, t::alpha(l.color, 0.5));
        }
        let hot = hovered == Some(i);
        rect(w, x, top, wd, h, t::alpha(t::bg0(), 0.9));
        if hot || l.tap != LevelTap::None {
            // A thin frame on tags that open something.
            let c = t::alpha(l.color, if hot { 0.8 } else { 0.25 });
            hline(w, x, x + wd, top, 1.0, c);
            hline(w, x, x + wd, top + h, 1.0, c);
            vline(w, x, top, top + h, 1.0, c);
            vline(w, x + wd, top, top + h, 1.0, c);
        }
        lab.paint(w, cx, x + 5.0, top + 1.5);
        hits.push(LevelHit { x, y: top, w: wd, h, idx: i, off });
        floor = top + h + 1.0;
    }
    hits
}

fn dotted(w: &mut Window, x0: f32, x1: f32, y: f32, c: Hsla) {
    let mut x = x0;
    while x < x1 {
        hline(w, x, (x + 3.0).min(x1), y, 1.0, c);
        x += 8.0;
    }
}

/// The details of the level whose tag the pointer rests on: a panel left of the tag, kept
/// inside the plot, the first line in the level's colour.
pub fn draw_level_detail(
    w: &mut Window,
    cx: &mut App,
    hit: &LevelHit,
    l: &Level,
    left: f32,
    top: f32,
    bottom: f32,
) {
    if l.detail.is_empty() || hit.off != 0 {
        return;
    }
    let labs: Vec<Label> = l
        .detail
        .iter()
        .enumerate()
        .map(|(k, s)| {
            Label::new(w, s.clone(), 10.5, if k == 0 { l.color } else { t::text() }, MONO)
        })
        .collect();
    let wd = labs.iter().map(|x| x.width()).fold(0.0, f32::max) + 20.0;
    let h = labs.len() as f32 * 16.0 + 12.0;
    let x = (hit.x - wd - 8.0).max(left + 4.0);
    let y = (hit.y + hit.h / 2.0 - h / 2.0).clamp(top + 4.0, (bottom - h - 4.0).max(top + 4.0));
    rect(w, x, y, wd, h, t::alpha(t::bg1(), 0.97));
    let c = t::alpha(l.color, 0.5);
    hline(w, x, x + wd, y, 1.0, c);
    hline(w, x, x + wd, y + h, 1.0, c);
    vline(w, x, y, y + h, 1.0, c);
    vline(w, x + wd, y, y + h, 1.0, c);
    for (k, lab) in labs.iter().enumerate() {
        lab.paint(w, cx, x + 10.0, y + 6.0 + k as f32 * 16.0);
    }
}

/// A small boxed tag; `anchor_x`: 0 left, 0.5 centre, 1 right of `x`. Returns its width.
#[allow(clippy::too_many_arguments)]
pub fn boxed(
    w: &mut Window,
    cx: &mut App,
    text: String,
    x: f32,
    y: f32,
    anchor_x: f32,
    bg: Hsla,
    fg: Hsla,
    max_right: Option<f32>,
) -> f32 {
    let lab = Label::new(w, text, 10.0, fg, MONO);
    let wd = lab.width() + 8.0;
    let mut left = x - anchor_x * wd;
    if let Some(m) = max_right {
        left = left.min(m - wd).max(0.0);
    }
    rect(w, left, y, wd, 16.0, bg);
    lab.paint(w, cx, left + 4.0, y + 1.5);
    wd
}

/// A dashed crosshair line.
pub fn cross_h(w: &mut Window, x0: f32, x1: f32, y: f32, c: Hsla) {
    let mut x = x0;
    while x < x1 {
        hline(w, x, (x + 2.0).min(x1), y, 1.0, c);
        x += 5.0;
    }
}

pub fn cross_v(w: &mut Window, x: f32, y0: f32, y1: f32, c: Hsla) {
    let mut y = y0;
    while y < y1 {
        vline(w, x, y, (y + 2.0).min(y1), 1.0, c);
        y += 5.0;
    }
}

/// A panel of lines (a selection's statistics), centred on `cx0`, kept in the plot.
pub fn panel(
    w: &mut Window,
    cx: &mut App,
    lines: &[String],
    cx0: f32,
    top: f32,
    left: f32,
    right: f32,
) {
    if lines.is_empty() {
        return;
    }
    let labs: Vec<Label> = lines
        .iter()
        .enumerate()
        .map(|(k, s)| {
            Label::new(w, s.clone(), 10.5, if k == 0 { t::acc_hi() } else { t::text() }, MONO)
        })
        .collect();
    let wd = labs.iter().map(|x| x.width()).fold(0.0, f32::max) + 16.0;
    let h = labs.len() as f32 * 15.0 + 12.0;
    let x = (cx0 - wd / 2.0).clamp(left + 4.0, (right - wd - 4.0).max(left + 4.0));
    rect(w, x, top, wd, h, t::alpha(t::bg1(), 0.95));
    for (k, lab) in labs.iter().enumerate() {
        lab.paint(w, cx, x + 8.0, top + 6.0 + k as f32 * 15.0);
    }
}
