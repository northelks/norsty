//! The shape map (plan V1, Agents → Studies): the newest P&F shapes known now on their two
//! principal axes (`search.shape_map`, Q6), each a dot coloured by what came after it when
//! that is known (green up, red down, its strength by the size of the move), grey while
//! the outcome is still ahead. The open symbol's shapes are ringed; a click on a dot opens
//! its symbol in Research.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, Pixels, canvas, div, prelude::*, px};
use nt_data::proto::research::ShapeMap;
use nt_kit::theme::{self as t, cap, num};

use super::page::Page;

/// How many of the newest shapes the map shows.
const POINTS: u64 = 1500;

/// One dot: the plane's coordinates, the symbol, the date and the return after it.
#[derive(Clone)]
struct Dot {
    x: f64,
    y: f64,
    symbol: String,
    date: String,
    ret: Option<f64>,
}

fn dots(map: &ShapeMap) -> Vec<Dot> {
    map.points
        .iter()
        .map(|p| Dot {
            x: p.x,
            y: p.y,
            symbol: p.symbol.clone(),
            date: p.date.clone(),
            ret: p.return_fraction,
        })
        .collect()
}

/// The plane's extent with a margin, so no dot sits on the edge.
#[derive(Clone, Copy)]
struct Extent {
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
}

impl Extent {
    fn of(dots: &[Dot]) -> Self {
        let fold = |f: fn(&Dot) -> f64| {
            dots.iter().map(f).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        let ((x0, x1), (y0, y1)) = (fold(|d| d.x), fold(|d| d.y));
        let (mx, my) = (((x1 - x0) * 0.04).max(1e-9), ((y1 - y0) * 0.04).max(1e-9));
        Self { x0: x0 - mx, x1: x1 + mx, y0: y0 - my, y1: y1 + my }
    }

    /// A dot's place inside `b`, y up.
    fn place(self, d: &Dot, b: Bounds<Pixels>) -> (f32, f32) {
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        let fx = ((d.x - self.x0) / (self.x1 - self.x0)) as f32;
        let fy = ((d.y - self.y0) / (self.y1 - self.y0)) as f32;
        (f32::from(b.origin.x) + fx * w, f32::from(b.origin.y) + (1.0 - fy) * h)
    }
}

/// The index of the dot nearest a point of the window, within twelve pixels.
fn nearest(dots: &[Dot], extent: Extent, b: Bounds<Pixels>, at: (f32, f32)) -> Option<usize> {
    dots.iter()
        .enumerate()
        .map(|(i, d)| {
            let (x, y) = extent.place(d, b);
            (i, (x - at.0).powi(2) + (y - at.1).powi(2))
        })
        .filter(|(_, d2)| *d2 <= 144.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

fn colour(ret: Option<f64>) -> gpui::Hsla {
    match ret {
        None => t::c(0.35),
        Some(r) => {
            let strength = (r.abs() / 0.1).clamp(0.25, 1.0) as f32;
            t::alpha(if r >= 0.0 { t::up_c() } else { t::down_c() }, strength)
        }
    }
}

pub fn shape_map(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    if p.got("shape_map").is_none() && !p.busy("shape_map") && p.failed("shape_map").is_none() {
        let rx = crate::feed::call(
            crate::hub::Store::Demo,
            "search.shape_map",
            serde_json::json!({ "n": POINTS }),
        );
        p.fetch_rx("shape_map", rx, cx);
    }
    let map = p.read::<ShapeMap>("shape_map");
    if let Some(e) = p.failed("shape_map") {
        return cap(e.to_owned(), 11.0, t::down_c()).into_any_element();
    }
    let Some(map) = map else {
        return cap("reading the shapes…", 11.0, t::dim()).into_any_element();
    };
    let all = dots(&map);
    if all.is_empty() {
        return nt_kit::empty("No shapes yet", "norsty shapes build fills the index")
            .into_any_element();
    }
    let explained = map.explained;
    let symbol = p.h(cx).symbol.clone();
    let extent = Extent::of(&all);
    let total = all.len();
    let known = all.iter().filter(|d| d.ret.is_some()).count();
    let up = all.iter().filter(|d| d.ret.is_some_and(|r| r > 0.0)).count();
    let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
    let (paint_dots, paint_bounds, paint_symbol) = (all.clone(), bounds.clone(), symbol.clone());
    let plot = canvas(
        move |b, _, _| paint_bounds.set(b),
        move |b, _, w, _| {
            // Unknown outcomes first, so the known ones stay on top.
            let mut order: Vec<&Dot> = paint_dots.iter().collect();
            order.sort_by_key(|d| d.ret.is_some());
            for d in order {
                let (x, y) = extent.place(d, b);
                nt_kit::rect(w, x - 2.0, y - 2.0, 4.0, 4.0, colour(d.ret));
            }
            for d in paint_dots.iter().filter(|d| d.symbol == paint_symbol) {
                let (x, y) = extent.place(d, b);
                nt_kit::hline(w, x - 5.0, x + 5.0, y - 5.0, 1.0, t::acc_hi());
                nt_kit::hline(w, x - 5.0, x + 5.0, y + 5.0, 1.0, t::acc_hi());
                nt_kit::vline(w, x - 5.0, y - 5.0, y + 5.0, 1.0, t::acc_hi());
                nt_kit::vline(w, x + 5.0, y - 5.0, y + 5.0, 1.0, t::acc_hi());
            }
        },
    )
    .size_full();
    let hovered = p.strs.get("shape_hover").cloned();
    let (hover_dots, click_dots) = (all.clone(), all);
    let (hover_bounds, click_bounds) = (bounds.clone(), bounds);
    let area = div()
        .id("shape-map")
        .flex_1()
        .min_h(px(0.))
        .relative()
        .border_1()
        .border_color(t::c(0.1))
        .bg(t::c(0.02))
        .cursor_crosshair()
        .on_mouse_move(cx.listener(move |p, e: &gpui::MouseMoveEvent, _, cx| {
            let at = (f32::from(e.position.x), f32::from(e.position.y));
            let label = nearest(&hover_dots, extent, hover_bounds.get(), at).map(|i| {
                let d = &hover_dots[i];
                let after = d.ret.map_or_else(
                    || "outcome ahead".to_owned(),
                    |r| format!("{:+.1}% after", r * 100.0),
                );
                format!("{} · {} · {after}", d.symbol, d.date)
            });
            if label.as_ref() != p.strs.get("shape_hover") {
                match label {
                    Some(text) => p.strs.insert("shape_hover", text),
                    None => p.strs.remove("shape_hover"),
                };
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |p, e: &gpui::ClickEvent, w, cx| {
            let at = (f32::from(e.position().x), f32::from(e.position().y));
            if let Some(i) = nearest(&click_dots, extent, click_bounds.get(), at) {
                let symbol = click_dots[i].symbol.clone();
                p.hub.update(cx, |h, cx| h.set_symbol(&symbol, cx));
                crate::shell::run_with(cx, "research", w);
            }
        }))
        .child(plot);
    div()
        .flex_1()
        .min_h(px(0.))
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(num(
                    format!(
                        "{} shapes · two axes keep {:.0}% of the variance · {known} with an outcome, {up} up",
                        total,
                        explained * 100.0
                    ),
                    10.5,
                    t::dim(),
                ))
                .child(div().flex_1())
                .child(num(hovered.unwrap_or_else(|| format!("{symbol} ringed · a click opens a symbol")), 10.5, t::acc_hi())),
        )
        .child(area)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::{Bounds, point, px, size};

    use super::{Dot, Extent, nearest};

    fn dot(x: f64, y: f64) -> Dot {
        Dot { x, y, symbol: "A".into(), date: String::new(), ret: None }
    }

    #[test]
    fn the_nearest_dot_is_found_within_reach_only() {
        let dots = vec![dot(0.0, 0.0), dot(1.0, 1.0)];
        let extent = Extent::of(&dots);
        let b = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(100.)));
        let (x, y) = extent.place(&dots[1], b);
        assert_eq!(nearest(&dots, extent, b, (x + 3.0, y)), Some(1));
        assert_eq!(nearest(&dots, extent, b, (50.0, 50.0)), None);
        // y grows upward: the higher dot is nearer the top.
        assert!(extent.place(&dots[1], b).1 < extent.place(&dots[0], b).1);
    }
}
