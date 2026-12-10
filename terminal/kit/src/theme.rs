//! The HUD look in the "white on black" palette: everything is built from black and the
//! shades of white. Lines are white at an opacity, captions a light grey, text near white,
//! what is on or selected pure white. Colour is rare and means something: a soft green for
//! what rises, a warm red for what falls or needs a look, amber for the agents' marks,
//! violet for the paper venue, a cold blue for information. Captions are condensed and
//! semi-bold, figures are medium, nothing is drawn thin.
//!
//! Two registers of one style (plan 3): **HUD** (Market, charts, header, splash: corners,
//! glow, ticks) and **calm** (logs, settings, big tables: the same colours and fonts, no
//! corners or glow, brighter body text, denser rows). The register belongs to a place, so
//! components take a [`Reg`].
//!
//! The font scale and the colour-blind palette are per-process settings kept in
//! thread-locals: every paint happens on the main thread.

use std::cell::Cell;

use gpui::{Div, FontWeight, Hsla, SharedString, div, prelude::*, px, rgb};

/// Black: the desk, a raised panel, a control.
pub const BG0: u32 = 0x000000;
pub const BG1: u32 = 0x0C0C0D;
pub const BG2: u32 = 0x18181A;
/// Light grey: lines (at an opacity), captions, the frame of everything.
pub const ACC: u32 = 0xD4D4D6;
/// Pure white: what is on or selected, the price tag, the main line of a chart.
pub const ACC_HI: u32 = 0xFFFFFF;
/// What rises: a soft green, the only green on the desk.
pub const UP: u32 = 0x6FDC9C;
/// Warm red: what falls or needs a look.
pub const ALERT: u32 = 0xFF5E57;
/// The MVP and the demo (stage D): the orange of norsty.org's accent, the same in every
/// palette, so the app, the site and the video share it.
pub const MVP: u32 = 0xE0A370;
/// Near white body text.
pub const TEXT: u32 = 0xF4F4F5;
/// Paper venue: violet, never used anywhere else.
pub const PAPER: u32 = 0xB79CFF;
/// The agents' marks and levels: amber.
pub const AGENT: u32 = 0xF2C063;
/// Information (the options' expected move, links): a cold blue.
pub const INFO: u32 = 0x6CB4FF;
/// Colour-blind pair: blue for up, orange for down (Okabe-Ito).
const CB_UP: u32 = 0x56B4E9;
const CB_DOWN: u32 = 0xE69F00;

pub const COND: &str = "Rajdhani";
pub const MONO: &str = "Share Tech Mono";

/// Which register a place is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reg {
    #[default]
    Hud,
    Calm,
}

impl Reg {
    /// Body text opacity: 0.8 in the HUD, 0.9 in the calm register.
    pub fn body(self) -> Hsla {
        text_a(if self == Reg::Calm { 0.94 } else { 0.88 })
    }
    pub fn row_h(self) -> f32 {
        let row = if self == Reg::Calm { 24.0 } else { 30.0 };
        row * scale().max(1.0) * if dense() { 0.75 } else { 1.0 }
    }
}

/// Font scale (Settings → General): Small, Normal, Large, Larger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontScale {
    Small,
    #[default]
    Normal,
    Large,
    Larger,
}

impl FontScale {
    pub const ALL: [FontScale; 4] =
        [FontScale::Small, FontScale::Normal, FontScale::Large, FontScale::Larger];
    pub fn factor(self) -> f32 {
        match self {
            FontScale::Small => 0.92,
            FontScale::Normal => 1.0,
            FontScale::Large => 1.1,
            FontScale::Larger => 1.22,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            FontScale::Small => "Small",
            FontScale::Normal => "Normal",
            FontScale::Large => "Large",
            FontScale::Larger => "Larger",
        }
    }
}

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static COLORBLIND: Cell<bool> = const { Cell::new(false) };
    static DENSE: Cell<bool> = const { Cell::new(false) };
}

/// The dense mode: rows a quarter lower (Settings → General).
pub fn set_dense(on: bool) {
    DENSE.with(|c| c.set(on));
}
pub fn dense() -> bool {
    DENSE.with(Cell::get)
}

pub fn set_scale(s: FontScale) {
    SCALE.with(|c| c.set(s.factor()));
}
/// The base size of all type before the user's scale: the HUD sizes were drawn too small to
/// read on a laptop screen, and black wants a size more.
pub const BASE: f32 = 1.18;

/// Every font size is multiplied by this: [`BASE`] times the user's scale.
pub fn scale() -> f32 {
    BASE * SCALE.with(Cell::get)
}
pub fn set_colorblind(on: bool) {
    COLORBLIND.with(|c| c.set(on));
}
pub fn colorblind() -> bool {
    COLORBLIND.with(Cell::get)
}

pub fn hex(h: u32) -> Hsla {
    rgb(h).into()
}

pub fn hexa(h: u32, a: f32) -> Hsla {
    let mut c = hex(h);
    c.a = a;
    c
}

pub fn alpha(mut c: Hsla, a: f32) -> Hsla {
    c.a = a;
    c
}

/// Mix two colours in RGB space.
pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (ra, rb) = (a.to_rgb(), b.to_rgb());
    let m = |x: f32, y: f32| x + (y - x) * t;
    gpui::Rgba { r: m(ra.r, rb.r), g: m(ra.g, rb.g), b: m(ra.b, rb.b), a: m(ra.a, rb.a) }.into()
}

/// The accent at an opacity.
pub fn c(a: f32) -> Hsla {
    hexa(ACC, a)
}

pub fn bg0() -> Hsla {
    hex(BG0)
}
pub fn bg1() -> Hsla {
    hex(BG1)
}
pub fn bg2() -> Hsla {
    hex(BG2)
}
pub fn text() -> Hsla {
    hex(TEXT)
}
pub fn text_a(a: f32) -> Hsla {
    hexa(TEXT, a)
}
pub fn acc() -> Hsla {
    hex(ACC)
}
pub fn acc_hi() -> Hsla {
    hex(ACC_HI)
}
pub fn alert() -> Hsla {
    hex(ALERT)
}
pub fn mvp() -> Hsla {
    hex(MVP)
}
pub fn paper() -> Hsla {
    hex(PAPER)
}
pub fn agent() -> Hsla {
    hex(AGENT)
}
pub fn info() -> Hsla {
    hex(INFO)
}
pub fn line() -> Hsla {
    c(0.28)
}
pub fn line_hi() -> Hsla {
    c(0.6)
}
pub fn dim() -> Hsla {
    c(0.86)
}
pub fn faint() -> Hsla {
    c(0.6)
}

/// What rises.
pub fn up_c() -> Hsla {
    if colorblind() { hex(CB_UP) } else { hex(UP) }
}
/// What falls.
pub fn down_c() -> Hsla {
    if colorblind() { hex(CB_DOWN) } else { alert() }
}

pub fn updown(v: f64) -> Hsla {
    if v >= 0.0 { up_c() } else { down_c() }
}

/// Small type grows more than large: 8 → 10, 11 → 12.7, 14 → 15.4; then the user's scale.
pub fn up(s: f32) -> f32 {
    (if s < 14.0 { s * 1.1 + 1.2 } else { s * 1.1 }) * scale()
}

/// Small caption: condensed, medium (the caller upper-cases).
pub fn cap(t: impl Into<SharedString>, size: f32, color: Hsla) -> Div {
    let s = up(size);
    div()
        .font_family(COND)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(s))
        .line_height(px(s * 1.15))
        .text_color(color)
        .whitespace_nowrap()
        .child(t.into())
}

/// Body text in the condensed face (wraps).
pub fn body(t: impl Into<SharedString>, size: f32, color: Hsla) -> Div {
    let s = size * 1.1 * scale();
    div()
        .font_family(COND)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(s))
        .line_height(px(s * 1.4))
        .text_color(color)
        .child(t.into())
}

/// Figures in tables: monospaced.
pub fn num(t: impl Into<SharedString>, size: f32, color: Hsla) -> Div {
    let size = size * scale();
    div()
        .font_family(MONO)
        .text_size(px(size))
        .line_height(px(size * 1.15))
        .text_color(color)
        .whitespace_nowrap()
        .child(t.into())
}

/// Large figures (medium: thin figures were hard to read on black).
pub fn big(t: impl Into<SharedString>, size: f32, color: Hsla) -> Div {
    let size = size * scale();
    div()
        .font_family(COND)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(size))
        .line_height(px(size))
        .text_color(color)
        .whitespace_nowrap()
        .child(t.into())
}

pub fn sign(v: f64, d: usize) -> String {
    format!("{}{:.*}", if v >= 0.0 { '+' } else { '−' }, d, v.abs())
}

pub fn pct(v: f64, d: usize) -> String {
    format!("{}%", sign(v * 100.0, d))
}

pub fn money(v: f64, signed: bool) -> String {
    let a = v.abs();
    let s = if a >= 1e9 {
        format!("{:.2}B", a / 1e9)
    } else if a >= 1e6 {
        format!("{:.2}M", a / 1e6)
    } else if a >= 1e4 {
        format!("{:.1}K", a / 1e3)
    } else {
        format!("{a:.0}")
    };
    let pre = if signed {
        if v >= 0.0 { "+" } else { "−" }
    } else if v < 0.0 {
        "−"
    } else {
        ""
    };
    format!("{pre}${s}")
}

/// A number with thin-space thousands separators: 1 234 567.89.
pub fn grouped(v: f64, d: usize) -> String {
    let s = format!("{:.*}", d, v.abs());
    let (int, frac) = s.split_once('.').map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
    let mut out = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    if v < 0.0 { format!("−{out}") } else { out }
}

/// Clock time in New York (UTC−5 in winter, as the Dart HUD) from epoch seconds.
pub fn ny_hms(epoch: i64) -> (i64, i64, i64) {
    let s = (epoch - 5 * 3600).rem_euclid(86_400);
    (s / 3600, s / 60 % 60, s % 60)
}

pub fn hm(epoch: i64) -> String {
    let (h, m, _) = ny_hms(epoch);
    format!("{h:02}:{m:02}")
}

pub fn hms(epoch: i64) -> String {
    let (h, m, s) = ny_hms(epoch);
    format!("{h:02}:{m:02}:{s:02}")
}

/// A civil date (y, m, d) from days since 1970-01-01 (Howard Hinnant's algorithm).
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "25 Nov 2026" in New York.
pub fn date(epoch: i64) -> String {
    let (y, m, d) = civil((epoch - 5 * 3600).div_euclid(86_400));
    format!("{d} {} {y}", MONTHS[m as usize - 1])
}

/// "25 Nov" in New York.
pub fn day(epoch: i64) -> String {
    let (_, m, d) = civil((epoch - 5 * 3600).div_euclid(86_400));
    format!("{d} {}", MONTHS[m as usize - 1])
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// "3m", "2h", "5d" ago.
pub fn ago(epoch: i64) -> String {
    let d = (now() - epoch).max(0);
    if d < 60 {
        format!("{d}s")
    } else if d < 3600 {
        format!("{}m", d / 60)
    } else if d < 86_400 {
        format!("{}h", d / 3600)
    } else {
        format!("{}d", d / 86_400)
    }
}
