//! The HUD parts (a port of `hud_kit.dart`): a region with corner brackets, the tick line,
//! ring gauges, segment meters, dots, sparklines, bracketed buttons, dense tables and stat
//! tiles, plus a few low-level paint helpers the charts share.

use std::f32::consts::PI;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Div, ElementId, Hsla, PathBuilder, Pixels, Point, SharedString,
    Stateful, TextRun, Window, canvas, div, fill, font, point, prelude::*, px, relative, size,
};

use crate::theme::{self as t, cap};

// ── paint helpers ───────────────────────────────────────────────────────────

pub fn hline(w: &mut Window, x0: f32, x1: f32, y: f32, th: f32, c: Hsla) {
    w.paint_quad(fill(
        Bounds::new(point(px(x0.min(x1)), px(y)), size(px((x1 - x0).abs()), px(th))),
        c,
    ));
}

pub fn vline(w: &mut Window, x: f32, y0: f32, y1: f32, th: f32, c: Hsla) {
    w.paint_quad(fill(
        Bounds::new(point(px(x), px(y0.min(y1))), size(px(th), px((y1 - y0).abs()))),
        c,
    ));
}

pub fn rect(w: &mut Window, x: f32, y: f32, wd: f32, h: f32, c: Hsla) {
    w.paint_quad(fill(Bounds::new(point(px(x), px(y)), size(px(wd), px(h))), c));
}

/// A stroked polyline.
pub fn poly(w: &mut Window, pts: &[(f32, f32)], th: f32, c: Hsla) {
    if pts.len() < 2 {
        return;
    }
    let mut b = PathBuilder::stroke(px(th));
    b.move_to(point(px(pts[0].0), px(pts[0].1)));
    for p in &pts[1..] {
        b.line_to(point(px(p.0), px(p.1)));
    }
    if let Ok(p) = b.build() {
        w.paint_path(p, c);
    }
}

/// A dashed straight line.
pub fn dashed(w: &mut Window, a: (f32, f32), b: (f32, f32), th: f32, c: Hsla) {
    let mut pb = PathBuilder::stroke(px(th)).dash_array(&[px(4.), px(3.)]);
    pb.move_to(point(px(a.0), px(a.1)));
    pb.line_to(point(px(b.0), px(b.1)));
    if let Ok(p) = pb.build() {
        w.paint_path(p, c);
    }
}

/// A filled polygon.
pub fn polygon(w: &mut Window, pts: &[(f32, f32)], c: Hsla) {
    if pts.len() < 3 {
        return;
    }
    let mut b = PathBuilder::fill();
    b.move_to(point(px(pts[0].0), px(pts[0].1)));
    for p in &pts[1..] {
        b.line_to(point(px(p.0), px(p.1)));
    }
    b.close();
    if let Ok(p) = b.build() {
        w.paint_path(p, c);
    }
}

/// Points of an arc around `o` from angle `a0` over `sweep` (radians, clockwise on screen).
pub fn arc_pts(o: (f32, f32), r: f32, a0: f32, sweep: f32) -> Vec<(f32, f32)> {
    let n = ((sweep.abs() * r / 3.0).ceil() as usize).clamp(2, 400);
    (0..=n)
        .map(|i| {
            let a = a0 + sweep * i as f32 / n as f32;
            (o.0 + r * a.cos(), o.1 + r * a.sin())
        })
        .collect()
}

/// A shaped single line of text, ready to measure and paint.
pub struct Label(gpui::ShapedLine, f32);

impl Label {
    pub fn new(
        w: &Window,
        text: impl Into<SharedString>,
        sz: f32,
        c: Hsla,
        family: &'static str,
    ) -> Self {
        let text = text.into();
        let sz = sz * crate::theme::scale();
        let run = TextRun {
            len: text.len(),
            font: {
                let mut f = font(family);
                if family == crate::theme::COND {
                    f.weight = gpui::FontWeight::SEMIBOLD;
                }
                f
            },
            color: c,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        Self(w.text_system().shape_line(text, px(sz), &[run], None), sz)
    }
    pub fn width(&self) -> f32 {
        f32::from(self.0.width)
    }
    pub fn paint(&self, w: &mut Window, cx: &mut App, x: f32, y: f32) {
        let _ =
            self.0.paint(point(px(x), px(y)), px(self.1 * 1.2), gpui::TextAlign::Left, None, w, cx);
    }
}

pub fn origin(b: &Bounds<Pixels>) -> (f32, f32, f32, f32) {
    (
        f32::from(b.origin.x),
        f32::from(b.origin.y),
        f32::from(b.size.width),
        f32::from(b.size.height),
    )
}

/// A canvas that only paints.
pub fn paint(f: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> gpui::Canvas<()> {
    canvas(|_, _, _| (), move |b, (), w, cx| f(b, w, cx))
}

// ── frame ───────────────────────────────────────────────────────────────────

/// A region of the HUD: a caption with a short code and a tick line, corner brackets and
/// no box. The caller sizes it.
pub fn frame(
    title: &str,
    code: Option<String>,
    trailing: Option<AnyElement>,
    child: impl IntoElement,
) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .min_h(px(0.))
        .min_w(px(0.))
        .px(px(10.))
        .py(px(8.))
        .child(
            paint(|b, w, _| {
                let (x, y, wd, h) = origin(&b);
                let c = t::line_hi();
                let l = 9.0;
                for (cx, cy, dx, dy) in [
                    (x, y, 1.0, 1.0),
                    (x + wd - 1.0, y, -1.0, 1.0),
                    (x, y + h - 1.0, 1.0, -1.0),
                    (x + wd - 1.0, y + h - 1.0, -1.0, -1.0),
                ] {
                    hline(w, cx, cx + l * dx, cy, 1.0, c);
                    vline(w, cx, cy, cy + l * dy, 1.0, c);
                }
            })
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(8.))
                .child(cap(title.to_uppercase(), 12.0, t::text_a(0.8)))
                .children(
                    code.map(|c| cap(c.to_uppercase(), 8.5, t::alpha(t::alert(), 0.85)).pb(px(1.))),
                )
                .child(div().flex_1())
                .children(trailing),
        )
        .child(div().h(px(4.)))
        .child(ticks())
        .child(div().h(px(6.)))
        .child(div().flex_1().min_h(px(0.)).flex().flex_col().child(child))
}

/// A hairline with small ticks under a caption.
pub fn ticks() -> impl IntoElement {
    paint(|b, w, _| {
        let (x, y, wd, h) = origin(&b);
        hline(w, x, x + wd, y + h - 1.0, 1.0, t::line());
        hline(w, x, x + wd.min(36.0), y + h - 1.5, 2.0, t::c(0.7));
        let mut tx = x + 48.0;
        while tx < x + wd {
            vline(w, tx, y, y + h, 1.0, t::line());
            tx += 24.0;
        }
    })
    .w_full()
    .h(px(4.))
}

// ── gauges ──────────────────────────────────────────────────────────────────

/// A ring gauge: value 0..1 as an arc over a dim track with ticks, the figure inside.
pub fn ring(value: f64, label: &str, sub: &str, alarm: f64, sz: f32) -> Div {
    let v = value.clamp(0.0, 1.0) as f32;
    let col = if value >= alarm { t::alert() } else { t::acc() };
    div()
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .relative()
                .size(px(sz))
                .child(
                    paint(move |b, w, _| {
                        let (x, y, wd, _) = origin(&b);
                        let o = (x + wd / 2.0, y + wd / 2.0);
                        let r = wd / 2.0 - 6.0;
                        poly(w, &arc_pts(o, r, 0.0, 2.0 * PI), 5.0, t::c(0.10));
                        poly(w, &arc_pts(o, r + 5.0, 0.0, 2.0 * PI), 1.0, t::line());
                        poly(w, &arc_pts(o, r - 7.0, 0.0, 2.0 * PI), 1.0, t::c(0.08));
                        if v > 0.0 {
                            let a = arc_pts(o, r, -PI / 2.0, 2.0 * PI * v);
                            poly(w, &a, 11.0, t::alpha(col, 0.12));
                            poly(w, &a, 5.0, col);
                        }
                        // The end of the arc: a short bright tick across the ring.
                        let e = -PI / 2.0 + 2.0 * PI * v;
                        poly(
                            w,
                            &[
                                (o.0 + e.cos() * (r - 6.0), o.1 + e.sin() * (r - 6.0)),
                                (o.0 + e.cos() * (r + 6.0), o.1 + e.sin() * (r + 6.0)),
                            ],
                            1.5,
                            t::acc_hi(),
                        );
                        for i in 0..40 {
                            let a = -PI / 2.0 + i as f32 * 2.0 * PI / 40.0;
                            let l = if i % 10 == 0 { 4.0 } else { 2.0 };
                            poly(
                                w,
                                &[
                                    (o.0 + a.cos() * (r + 8.0), o.1 + a.sin() * (r + 8.0)),
                                    (o.0 + a.cos() * (r + 8.0 + l), o.1 + a.sin() * (r + 8.0 + l)),
                                ],
                                1.0,
                                t::c(0.3),
                            );
                        }
                    })
                    .absolute()
                    .size_full(),
                )
                .child(
                    div()
                        .absolute()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(t::big(format!("{:.1}", v * 100.0), sz * 0.24, t::text())),
                ),
        )
        .child(div().h(px(6.)))
        .child(cap(label.to_uppercase(), 9.5, t::text_a(0.7)))
        .child(cap(sub.to_uppercase(), 8.0, t::faint()))
}

/// A meter of thin segments: `value` of the whole lit.
pub fn segbar(value: f64, segments: usize, height: f32, c: Hsla) -> impl IntoElement {
    let v = value.clamp(0.0, 1.0);
    paint(move |b, w, _| {
        let (x, y, wd, h) = origin(&b);
        let sw = wd / segments as f32;
        let lit = (v * segments as f64).round() as usize;
        for i in 0..segments {
            let col = t::alpha(c, if i < lit { 0.85 } else { 0.07 });
            rect(w, x + i as f32 * sw + 1.0, y, (sw - 2.5).max(1.0), h, col);
        }
    })
    .w_full()
    .h(px(height))
}

/// A small sparkline.
pub fn spark(v: Vec<f64>, c: Hsla, wd: f32, h: f32) -> impl IntoElement {
    paint(move |b, w, _| {
        if v.len() < 2 {
            return;
        }
        let (x, y, bw, bh) = origin(&b);
        let lo = v.iter().cloned().fold(f64::INFINITY, f64::min);
        let hi = v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let span = if hi - lo == 0.0 { 1.0 } else { hi - lo };
        let pts: Vec<_> = v
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (x + i as f32 / (v.len() - 1) as f32 * bw, y + bh - ((p - lo) / span) as f32 * bh)
            })
            .collect();
        poly(w, &pts, 1.0, t::alpha(c, 0.8));
    })
    .w(px(wd))
    .h(px(h))
}

// ── controls ────────────────────────────────────────────────────────────────

/// Bracketed button: [ LABEL ], the active one filled. The caller adds `on_click`.
pub fn button(id: impl Into<ElementId>, label: &str, active: bool, c: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(12.))
        .py(px(4.))
        .border_1()
        .cursor_pointer()
        .border_color(t::alpha(c, if active { 0.7 } else { 0.2 }))
        .when(active, |d| d.bg(t::alpha(c, 0.16)))
        .hover(|s| {
            s.bg(t::alpha(c, if active { 0.16 } else { 0.06 }))
                .border_color(t::alpha(c, if active { 0.7 } else { 0.4 }))
        })
        .child(cap(
            label.to_uppercase(),
            10.5,
            if active { t::acc_hi() } else { t::alpha(c, 0.75) },
        ))
}

pub type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A table column: caption, flex share, left-aligned (else right, as figures).
pub struct Col(pub &'static str, pub f32, pub bool);

/// A dense table of mono figures: a caption header, rows, the hovered or picked row boxed.
pub fn table(
    id: &'static str,
    cols: &[Col],
    rows: Vec<Vec<AnyElement>>,
    picked: Option<usize>,
    row_h: f32,
    on_pick: Option<Pick>,
) -> Div {
    let total: f32 = cols.iter().map(|c| c.1).sum();
    let shares: Vec<(f32, bool)> = cols.iter().map(|c| (c.1 / total, c.2)).collect();
    let cell = |share: f32, left: bool, el: AnyElement| {
        div()
            .w(relative(share))
            .flex_shrink_0()
            .flex()
            .items_center()
            .overflow_hidden()
            .when(left, |d| d.justify_start())
            .when(!left, |d| d.justify_end())
            .child(el)
    };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(
            div().flex().px(px(4.)).children(
                cols.iter()
                    .zip(&shares)
                    .map(|(c, &(s, l))| cell(s, l, cap(c.0, 9.0, t::dim()).into_any_element())),
            ),
        )
        .child(div().h(px(4.)))
        .child(div().id(id).flex_1().min_h(px(0.)).overflow_y_scroll().children(
            rows.into_iter().enumerate().map(|(r, row)| {
                let on = picked == Some(r);
                let pick = on_pick.clone();
                div()
                    .id(("row", r))
                    .h(px(row_h))
                    .flex()
                    .items_center()
                    .px(px(4.))
                    .border_1()
                    .border_color(if on { t::c(0.55) } else { t::c(0.0) })
                    .when(on, |d| d.bg(t::c(0.10)))
                    .when(!on, |d| d.hover(|s| s.bg(t::c(0.05))))
                    .when_some(pick, |d, p| {
                        d.cursor_pointer().on_click(move |_, w, cx| p(r, w, cx))
                    })
                    .children(row.into_iter().zip(&shares).map(|(el, &(s, l))| cell(s, l, el)))
            }),
        ))
}

pub fn gap(w: f32) -> Div {
    div().w(px(w)).flex_shrink_0()
}

#[allow(dead_code)]
pub fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

/// Four corner brackets over the whole parent (absolute).
pub fn corners(c: Hsla, l: f32) -> impl IntoElement {
    paint(move |b, w, _| {
        let (x, y, wd, h) = origin(&b);
        for (cx, cy, dx, dy) in [
            (x, y, 1.0, 1.0),
            (x + wd - 1.0, y, -1.0, 1.0),
            (x, y + h - 1.0, 1.0, -1.0),
            (x + wd - 1.0, y + h - 1.0, -1.0, -1.0),
        ] {
            hline(w, cx, cx + l * dx, cy, 1.0, c);
            vline(w, cx, cy, cy + l * dy, 1.0, c);
        }
    })
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A hairline frame with brighter corners (absolute over the parent).
pub fn frame_lines(c: Hsla) -> impl IntoElement {
    paint(move |b, w, _| {
        let (x, y, wd, h) = origin(&b);
        let faint = crate::theme::alpha(c, c.a * 0.4);
        hline(w, x, x + wd, y, 1.0, faint);
        hline(w, x, x + wd, y + h - 1.0, 1.0, faint);
        vline(w, x, y, y + h, 1.0, faint);
        vline(w, x + wd - 1.0, y, y + h, 1.0, faint);
        let l = 12.0;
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
    .size_full()
}

/// Loading as a small Point & Figure chart drawing itself (`pnf_loader.dart`): columns of
/// X and O fill box by box with the progress, the newest box breathes; with no progress
/// known the chart loops. An optional line under it.
pub fn pnf_loader(
    id: impl Into<ElementId>,
    progress: Option<f64>,
    height: f32,
    label: Option<String>,
) -> AnyElement {
    use gpui::{Animation, AnimationExt};
    const COLS: [(bool, i32, i32); 6] =
        [(true, 1, 3), (false, 2, 2), (true, 2, 3), (false, 3, 2), (true, 3, 3), (false, 4, 2)];
    let drawing = div().h(px(height)).w(px(height * 1.2)).opacity(0.75).with_animation(
        id,
        Animation::new(std::time::Duration::from_millis(2400)).repeat(),
        move |d, k| {
            let fill = progress.unwrap_or(f64::from(k)) as f32;
            d.child(
                paint(move |b, w, _| {
                    let (x0, y0, wd, h) = origin(&b);
                    let total: i32 = COLS.iter().map(|c| c.2).sum();
                    let rows = 7.0;
                    let cell =
                        (h / (rows - 1.0)).min(9.0_f32.max(h / 8.0)).min(wd / COLS.len() as f32);
                    let drawn = (fill.clamp(0.0, 1.0) * total as f32).floor() as i32;
                    let mut n = 0;
                    for (i, (is_x, lo, cnt)) in COLS.iter().enumerate() {
                        for j in 0..*cnt {
                            let level = if *is_x { lo + j } else { lo + cnt - 1 - j };
                            let cx = x0 + i as f32 * cell + cell / 2.0;
                            let cy = y0 + h - (level as f32 - 0.5) * cell;
                            let newest = n == drawn;
                            let on = n < drawn;
                            n += 1;
                            if !on && !newest {
                                rect(w, cx - 0.8, cy - 0.8, 1.6, 1.6, t::c(0.14));
                                continue;
                            }
                            let a = if newest {
                                0.35 + 0.65 * (0.5 + 0.5 * (k * std::f32::consts::PI * 6.0).sin())
                            } else {
                                1.0
                            };
                            let c = if *is_x {
                                t::alpha(t::acc_hi(), a)
                            } else {
                                t::alpha(t::text(), 0.85 * a)
                            };
                            let r = cell * 0.3;
                            if *is_x {
                                poly(w, &[(cx - r, cy - r), (cx + r, cy + r)], 1.2, c);
                                poly(w, &[(cx - r, cy + r), (cx + r, cy - r)], 1.2, c);
                            } else {
                                let mut pts =
                                    arc_pts((cx, cy), r * 1.05, 0.0, std::f32::consts::TAU);
                                if let Some(p0) = pts.first().copied() {
                                    pts.push(p0);
                                }
                                poly(w, &pts, 1.2, c);
                            }
                        }
                    }
                })
                .size_full(),
            )
        },
    );
    match label {
        None => drawing.into_any_element(),
        Some(l) => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(drawing)
            .child(crate::theme::num(l, 11.0, t::text_a(0.5)))
            .into_any_element(),
    }
}
