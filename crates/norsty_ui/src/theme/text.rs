//! The four ways of writing: a caption, body text, a figure, a large figure.

use gpui::{Div, FontWeight, Hsla, SharedString, div, prelude::*, px};

use super::{COND, MONO, scale};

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
