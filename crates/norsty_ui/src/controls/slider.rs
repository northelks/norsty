//! A slider.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, Div, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Stateful,
    Window, canvas, div, prelude::*, px,
};

use crate::controls::OnF64;
use crate::draw::{hline, origin, vline};
use crate::theme::{self as t};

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
