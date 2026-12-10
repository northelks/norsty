//! SVG output: a [`Scene`] painted as an SVG document with a [`Palette`].

use std::fmt::Write as _;

use crate::layout::{Anchor, Op, Paint, Scene};
use crate::spec::Role;

/// Colours for the roles, as `0xRRGGBB`.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub background: Option<u32>,
    pub text: u32,
    pub dim: u32,
    pub grid: u32,
    pub up: u32,
    pub down: u32,
    pub accent: u32,
    pub bench: u32,
    pub alert: u32,
    pub agent: u32,
    pub series: [u32; 6],
    pub font: &'static str,
}

impl Palette {
    /// The Terminal's dark look (the HUD theme).
    pub const DARK: Palette = Palette {
        background: Some(0x0C0C0D),
        text: 0xF4F4F5,
        dim: 0x9A9AA0,
        grid: 0x232326,
        up: 0x6FDC9C,
        down: 0xFF5E57,
        accent: 0xFFFFFF,
        bench: 0x6B6B70,
        alert: 0xFF5E57,
        agent: 0xF2C063,
        series: [0x6CB4FF, 0xF2C063, 0xB79CFF, 0x6FDC9C, 0xFF8A65, 0xD4D4D6],
        font: "Share Tech Mono, ui-monospace, Menlo, monospace",
    };
    /// A light look for reports and e-mail-like surfaces.
    pub const LIGHT: Palette = Palette {
        background: Some(0xFFFFFF),
        text: 0x18181A,
        dim: 0x6B6B70,
        grid: 0xE6E6E8,
        up: 0x1E9E5A,
        down: 0xD93A33,
        accent: 0x18181A,
        bench: 0xA0A0A6,
        alert: 0xD93A33,
        agent: 0xB7811A,
        series: [0x2F7FD8, 0xB7811A, 0x7B5CD6, 0x1E9E5A, 0xD9603B, 0x55555A],
        font: "ui-monospace, Menlo, monospace",
    };

    pub fn color(&self, r: Role) -> u32 {
        match r {
            Role::Text => self.text,
            Role::Dim => self.dim,
            Role::Grid => self.grid,
            Role::Up => self.up,
            Role::Down => self.down,
            Role::Accent => self.accent,
            Role::Bench => self.bench,
            Role::Alert => self.alert,
            Role::Agent => self.agent,
            Role::Series(i) => self.series[i as usize % self.series.len()],
        }
    }
}

fn paint(p: &Palette, x: Paint) -> String {
    format!("#{:06x}\" {}-opacity=\"{:.3}", p.color(x.role), "{k}", x.alpha)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn pts(v: &[(f32, f32)]) -> String {
    let mut s = String::with_capacity(v.len() * 12);
    for (i, (x, y)) in v.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        let _ = write!(s, "{x:.1},{y:.1}");
    }
    s
}

/// The scene as a standalone SVG document.
pub fn to_svg(s: &Scene, p: &Palette) -> String {
    let mut o = String::new();
    let _ = write!(
        o,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" font-family=\"{f}\">",
        w = s.width,
        h = s.height,
        f = esc(p.font)
    );
    if let Some(bg) = p.background {
        let _ = write!(o, "<rect width=\"100%\" height=\"100%\" fill=\"#{bg:06x}\"/>");
    }
    for op in &s.ops {
        match op {
            Op::Rect { x, y, w, h, fill } => {
                let _ = write!(
                    o,
                    "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" fill=\"{}\"/>",
                    paint(p, *fill).replace("{k}", "fill")
                );
            }
            Op::Path { pts: v, stroke, width, dashed } => {
                let dash = if *dashed { " stroke-dasharray=\"4 3\"" } else { "" };
                let _ = write!(
                    o,
                    "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{width}\"{dash} stroke-linejoin=\"round\"/>",
                    pts(v),
                    paint(p, *stroke).replace("{k}", "stroke")
                );
            }
            Op::Fill { pts: v, fill } => {
                let _ = write!(
                    o,
                    "<polygon points=\"{}\" fill=\"{}\"/>",
                    pts(v),
                    paint(p, *fill).replace("{k}", "fill")
                );
            }
            Op::Circle { cx, cy, r, stroke, width } => {
                let _ = write!(
                    o,
                    "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{r:.1}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{width}\"/>",
                    paint(p, *stroke).replace("{k}", "stroke")
                );
            }
            Op::Text { x, y, text, size, paint: c, anchor } => {
                let a = match anchor {
                    Anchor::Start => "start",
                    Anchor::Middle => "middle",
                    Anchor::End => "end",
                };
                // `y` is the top of the text; SVG places the baseline, about 0.8 em lower.
                let _ = write!(
                    o,
                    "<text x=\"{x:.1}\" y=\"{:.1}\" font-size=\"{size}\" text-anchor=\"{a}\" fill=\"{}\">{}</text>",
                    y + size * 0.8,
                    paint(p, *c).replace("{k}", "fill"),
                    esc(text)
                );
            }
        }
    }
    o.push_str("</svg>");
    o
}
