//! Cleaning untrusted text from the network: entities decoded, tags, control characters and invisible
//! Unicode (tag characters, bidi overrides, zero-width marks) removed, length bounded.

use std::sync::LazyLock;

use regex::Regex;

/// Characters that can hide text from a person but not from a model.
fn invisible(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x034F | 0x061C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFE00..=0xFE0F
        | 0xFEFF | 0xFFA0 | 0xE0000..=0xE007F | 0xE0100..=0xE01EF)
}

fn control(c: char) -> bool {
    matches!(c as u32, 0x00..=0x1F | 0x7F..=0x9F | 0x200B..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069)
}

static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]{0,2000}>").expect("re"));

/// HTML entities as `html.unescape` reads the common ones.
fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end =
            rest[1..].find(|c: char| c == ';' || c == '&' || c.is_whitespace()).map(|j| j + 1);
        let Some(e) = end.filter(|e| rest.as_bytes().get(*e) == Some(&b';') && *e <= 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..e];
        let ch: Option<String> = if let Some(n) = name.strip_prefix('#') {
            let v = if let Some(h) = n.strip_prefix(['x', 'X']) {
                u32::from_str_radix(h, 16).ok()
            } else {
                n.parse().ok()
            };
            v.and_then(char::from_u32).map(String::from)
        } else {
            match name {
                "amp" => Some("&"),
                "lt" => Some("<"),
                "gt" => Some(">"),
                "quot" => Some("\""),
                "apos" => Some("'"),
                "nbsp" => Some("\u{a0}"),
                "rsquo" => Some("\u{2019}"),
                "lsquo" => Some("\u{2018}"),
                "ldquo" => Some("\u{201c}"),
                "rdquo" => Some("\u{201d}"),
                "mdash" => Some("\u{2014}"),
                "ndash" => Some("\u{2013}"),
                "hellip" => Some("\u{2026}"),
                "copy" => Some("\u{a9}"),
                "reg" => Some("\u{ae}"),
                "trade" => Some("\u{2122}"),
                _ => None,
            }
            .map(String::from)
        };
        match ch {
            Some(c) => {
                out.push_str(&c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn bound(text: String, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text;
    }
    let cut: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// Plain text: entities decoded, tags and control characters removed, bounded.
pub fn clean_text(value: &str, limit: usize) -> String {
    let t: String = unescape(value).chars().filter(|c| !invisible(*c)).collect();
    let t = TAG.replace_all(&t, " ");
    let t: String = t.chars().map(|c| if control(c) { ' ' } else { c }).collect();
    bound(t.split_whitespace().collect::<Vec<_>>().join(" "), limit)
}

/// Only absolute http(s) links survive.
pub fn safe_url(value: &str) -> String {
    let u = value.trim();
    let ok = (u.starts_with("http://") || u.starts_with("https://"))
        && u.len() <= 2000
        && u.split("://").nth(1).is_some_and(|r| !r.is_empty() && !r.starts_with('/'));
    if ok { u.to_string() } else { String::new() }
}
