//! The colours, by what they mean.

use gpui::{Hsla, rgb};

use super::colorblind;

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
/// The function agents and the types in code: rust.
pub const RUST: u32 = 0xD0713F;
/// Information (the options' expected move, links): a cold blue.
pub const INFO: u32 = 0x6CB4FF;
/// Colour-blind pair: blue for up, orange for down (Okabe-Ito).
const CB_UP: u32 = 0x56B4E9;
const CB_DOWN: u32 = 0xE69F00;
pub const COND: &str = "Rajdhani";
pub const MONO: &str = "Share Tech Mono";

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

pub fn rust() -> Hsla {
    hex(RUST)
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
