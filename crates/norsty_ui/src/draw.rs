//! What charts and components paint with: lines, shapes, a line of text, a canvas.

use gpui::{
    App, Bounds, Hsla, PathBuilder, Pixels, SharedString, TextRun, Window, canvas, fill, font,
    point, px, size,
};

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
