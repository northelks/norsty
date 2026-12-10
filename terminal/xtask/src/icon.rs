//! `cargo xtask icon`: `assets/icon/app-icon.png` (the norsty.org icon) into the macOS icon
//! set `assets/icon/app_icon_<n>.png` (`bundle.sh` uses the 1024 one).
//!
//! The artwork is scaled down inside a black rounded square and its edges are feathered into
//! the black, so nothing touches the square's edges; everything outside the square is
//! transparent, with the usual macOS margin around it.

use anyhow::Context;
use std::path::Path;
use tiny_skia::{
    FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, PixmapPaint, SpreadMode,
    Transform,
};

/// Apple's macOS icon grid: the canvas, the square and its corner radius.
const S: u32 = 1024;
const BODY: u32 = 824;
const RADIUS: f32 = 185.0;
/// The artwork's size relative to the square, and the width of its fade into black.
const INNER: f32 = 0.88;
const FEATHER: f32 = 0.07;

/// A rounded rectangle as a path (cubic corners).
fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> tiny_skia::Path {
    let k = r * 0.552_284_8;
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish().expect("a rounded rectangle")
}

/// Signed distance from (px, py) to a rounded rectangle (negative inside).
fn sd_rounded(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> f32 {
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (hx, hy) = ((x1 - x0) / 2.0 - r, (y1 - y0) / 2.0 - r);
    let (qx, qy) = ((px - cx).abs() - hx, (py - cy).abs() - hy);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// The complementary error function (Abramowitz and Stegun 7.1.26).
fn erfc(x: f32) -> f32 {
    let z = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let poly = t
        * (0.254_829_6
            + t * (-0.284_496_7 + t * (1.421_413_7 + t * (-1.453_152 + t * 1.061_405_4))));
    let r = poly * (-z * z).exp();
    if x >= 0.0 { r } else { 2.0 - r }
}

/// `src` drawn into a `w` × `h` pixmap, scaled to fit it.
fn scaled(src: &Pixmap, w: u32, h: u32) -> anyhow::Result<Pixmap> {
    let mut out = Pixmap::new(w, h).context("pixmap")?;
    let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..PixmapPaint::default() };
    let t = Transform::from_scale(w as f32 / src.width() as f32, h as f32 / src.height() as f32);
    out.draw_pixmap(0, 0, src.as_ref(), &paint, t, None);
    Ok(out)
}

pub fn build(repo: &Path) -> anyhow::Result<()> {
    let src_path = repo.join("assets/icon/app-icon.png");
    let out = repo.join("assets/icon");
    std::fs::create_dir_all(&out)?;
    let src = Pixmap::load_png(&src_path).with_context(|| src_path.display().to_string())?;

    // The artwork at its size, its edges faded out: a blurred rounded rectangle, worked out
    // directly (a Gaussian blur of an edge is erfc of the distance to it).
    let size = (BODY as f32 * INNER).round() as u32;
    let mut art = scaled(&src, size, size)?;
    let inset = (size as f32 * FEATHER).round();
    let sigma = inset / 2.0;
    let (lo, hi, r) = (inset, size as f32 - inset, (RADIUS * INNER).round());
    for (i, px) in art.pixels_mut().iter_mut().enumerate() {
        let (x, y) = ((i as u32 % size) as f32 + 0.5, (i as u32 / size) as f32 + 0.5);
        let d = sd_rounded(x, y, lo, lo, hi, hi, r);
        let a = (0.5 * erfc(d / (sigma * std::f32::consts::SQRT_2))).clamp(0.0, 1.0);
        let k = |c: u8| (f32::from(c) * a).round() as u8;
        *px = tiny_skia::PremultipliedColorU8::from_rgba(
            k(px.red()),
            k(px.green()),
            k(px.blue()),
            k(px.alpha()),
        )
        .expect("premultiplied");
    }

    // On a black square, centred.
    let mut body = Pixmap::new(BODY, BODY).context("pixmap")?;
    body.fill(tiny_skia::Color::BLACK);
    let off = ((BODY - size) / 2) as i32;
    body.draw_pixmap(off, off, art.as_ref(), &PixmapPaint::default(), Transform::identity(), None);

    // The square cut with rounded corners, in the macOS margin.
    let pad = ((S - BODY) / 2) as f32;
    let mut canvas = Pixmap::new(S, S).context("pixmap")?;
    let paint = Paint {
        shader: Pattern::new(
            body.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Nearest,
            1.0,
            Transform::from_translate(pad, pad),
        ),
        anti_alias: true,
        ..Paint::default()
    };
    let path = rounded(pad, pad, BODY as f32, BODY as f32, RADIUS);
    canvas.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);

    // Each smaller size halves the one before, so no size skips pixels.
    let mut cur = canvas;
    let mut n = S;
    loop {
        cur.save_png(out.join(format!("app_icon_{n}.png")))?;
        if n == 16 {
            break;
        }
        n /= 2;
        cur = scaled(&cur, n, n)?;
    }
    println!("wrote {}", out.display());
    Ok(())
}
