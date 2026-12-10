//! The GPUI renderer of the chart core (K13, "charts-gpui"): a `norsty_charts::Chart` is laid
//! out at the element's size and its draw ops painted with the HUD primitives. The same spec
//! renders as SVG or PNG on a server (`norsty_charts::svg`, `png`) and in the Lab.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Hsla, prelude::*};
use norsty_charts::{Anchor, Chart, Op, Paint, Role, Scene, layout};
use nt_kit::hud::{Label, arc_pts, dashed, origin, paint, poly, polygon, rect};
use nt_kit::theme::{self as t, MONO};

/// A role in the Terminal's theme.
pub fn color(r: Role) -> Hsla {
    match r {
        Role::Text => t::text(),
        Role::Dim => t::text_a(0.6),
        Role::Grid => t::c(0.05),
        Role::Up => t::up_c(),
        Role::Down => t::down_c(),
        Role::Accent => t::acc_hi(),
        Role::Bench => t::text_a(0.35),
        Role::Alert => t::alert(),
        Role::Agent => t::agent(),
        Role::Series(i) => {
            [t::info(), t::agent(), t::paper(), t::up_c(), t::alert(), t::acc()][i as usize % 6]
        }
    }
}

fn hsla(p: Paint) -> Hsla {
    t::alpha(color(p.role), p.alpha * color(p.role).a)
}

/// Paints a laid-out scene with its top-left at `(x0, y0)`.
pub fn paint_scene(w: &mut gpui::Window, cx: &mut gpui::App, s: &Scene, x0: f32, y0: f32) {
    let at = |v: &[(f32, f32)]| v.iter().map(|(x, y)| (x0 + x, y0 + y)).collect::<Vec<_>>();
    for op in &s.ops {
        match op {
            Op::Rect { x, y, w: wd, h, fill } => rect(w, x0 + x, y0 + y, *wd, *h, hsla(*fill)),
            Op::Path { pts, stroke, width, dashed: d } => {
                let v = at(pts);
                if *d {
                    for pair in v.windows(2) {
                        dashed(w, pair[0], pair[1], *width, hsla(*stroke));
                    }
                } else {
                    poly(w, &v, *width, hsla(*stroke));
                }
            }
            Op::Fill { pts, fill } => polygon(w, &at(pts), hsla(*fill)),
            Op::Circle { cx: ccx, cy, r, stroke, width } => {
                let mut v = arc_pts((x0 + ccx, y0 + cy), *r, 0.0, std::f32::consts::TAU);
                if let Some(f) = v.first().copied() {
                    v.push(f);
                }
                poly(w, &v, *width, hsla(*stroke));
            }
            Op::Text { x, y, text, size, paint: p, anchor } => {
                let l = Label::new(w, text.clone(), *size, hsla(*p), MONO);
                let dx = match anchor {
                    Anchor::Start => 0.0,
                    Anchor::Middle => l.width() / 2.0,
                    Anchor::End => l.width(),
                };
                l.paint(w, cx, x0 + x - dx, y0 + y);
            }
        }
    }
}

/// A chart element that fills its parent; `last` gets the scene of the last frame (for
/// mouse handlers: `index_at`, `value_at`).
pub fn chart(spec: Rc<Chart>, last: Option<Rc<RefCell<Scene>>>) -> impl IntoElement {
    paint(move |b, w, cx| {
        let (x, y, wd, h) = origin(&b);
        let s = layout(&spec, wd, h);
        paint_scene(w, cx, &s, x, y);
        if let Some(l) = &last {
            *l.borrow_mut() = s;
        }
    })
    .size_full()
}
