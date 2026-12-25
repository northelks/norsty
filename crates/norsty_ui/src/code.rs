//! Rust to read: pieces of a file with numbered, coloured lines. The text is not a field: it
//! cannot be typed into.

use std::ops::Range;

use gpui::{HighlightStyle, Hsla, SharedString, StyledText, div, prelude::*, px};

use crate::theme::{self as t};

const KEYWORDS: &[&str] = &[
    "as", "async", "await", "const", "dyn", "else", "enum", "false", "fn", "for", "if", "impl",
    "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "static",
    "struct", "trait", "true", "type", "use", "where", "while",
];

/// The face of code, the site's.
pub const FACE: &str = "Menlo";
pub const SIZE: f32 = 11.0;
/// The width of a character of [`FACE`], in parts of its size.
const ADVANCE: f32 = 0.602;

/// A line with the colours of its parts.
#[derive(Debug, Clone)]
pub struct Line {
    /// The spaces it starts with; they are not in `text`, so what wraps keeps them.
    indent: usize,
    text: SharedString,
    colours: Vec<(Range<usize>, Hsla)>,
}

/// Where a string that starts `text` ends, its closing quote included.
fn string_end(text: &str) -> usize {
    let mut escaped = false;
    for (i, c) in text.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return i + 1,
            _ => {}
        }
    }
    text.len()
}

fn line(text: &str) -> Line {
    let indent = text.len() - text.trim_start().len();
    let text = text.trim_start();
    let mut colours = Vec::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let word = c.is_alphanumeric() || c == '_';
        let long = if rest.starts_with("//") {
            rest.len()
        } else if c == '"' {
            string_end(rest)
        } else if word {
            rest.find(|x: char| !x.is_alphanumeric() && x != '_').unwrap_or(rest.len())
        } else {
            c.len_utf8()
        };
        let (token, after) = rest.split_at(long);
        let colour = if token.starts_with("//") {
            Some(t::hex(0x8A_8A90))
        } else if c == '"' {
            Some(t::up_c())
        } else if KEYWORDS.contains(&token) {
            Some(t::mvp())
        } else if c.is_ascii_digit() {
            Some(t::agent())
        } else if c.is_uppercase() {
            Some(t::rust())
        } else if word && after.starts_with('(') {
            Some(t::acc_hi())
        } else {
            None
        };
        colours.extend(colour.map(|colour| (at..at + long, colour)));
        at += long;
    }
    Line { indent, text: text.to_owned().into(), colours }
}

/// `lines` with their colours; keep them, colouring is not free.
#[must_use]
pub fn lines(lines: &[&str]) -> Vec<Line> {
    lines.iter().map(|text| line(text)).collect()
}

/// The spaces every line of `lines` starts with.
#[must_use]
pub fn shared_indent(lines: &[Line]) -> usize {
    lines.iter().filter(|l| !l.text.is_empty()).map(|l| l.indent).min().unwrap_or(0)
}

/// The column of the line numbers, so that what stands between two pieces can keep it.
#[must_use]
pub fn gutter() -> f32 {
    SIZE * t::scale() * 3.2
}

fn styled(line: &Line) -> StyledText {
    StyledText::new(line.text.clone()).with_highlights(line.colours.iter().map(|(at, colour)| {
        (at.clone(), HighlightStyle { color: Some(*colour), ..HighlightStyle::default() })
    }))
}

/// One line of code by itself, such as a signature.
#[must_use]
pub fn snippet(code: &str, size: f32) -> gpui::Div {
    div()
        .font_family(FACE)
        .text_size(px(size * t::scale()))
        .text_color(t::text_a(0.86))
        .child(styled(&line(code)))
}

/// A piece of a file, its first line numbered `from`, moved left by `shift` spaces. It is as
/// tall as its lines, and a line too long for it wraps.
#[must_use]
pub fn piece(lines: &[Line], from: usize, shift: usize) -> gpui::Div {
    let size = SIZE * t::scale();
    div()
        .font_family(FACE)
        .text_size(px(size))
        .line_height(px(size * 1.5))
        .text_color(t::text_a(0.86))
        .children(lines.iter().enumerate().map(|(i, line)| {
            div()
                .flex()
                .child(
                    div()
                        .w(px(gutter()))
                        .flex_shrink_0()
                        .pr(px(size))
                        .flex()
                        .justify_end()
                        .text_color(t::c(0.3))
                        .child((from + i).to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .min_h(px(size * 1.5))
                        .pl(px(line.indent.saturating_sub(shift) as f32 * size * ADVANCE))
                        .child(styled(line)),
                )
        }))
}
