//! Numbers, money and times as text: every screen writes them the same way. Times are New
//! York's.

use norsty_market::time::zoned;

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

pub fn hm(epoch: i64) -> String {
    zoned(epoch).strftime("%H:%M").to_string()
}

pub fn hms(epoch: i64) -> String {
    zoned(epoch).strftime("%H:%M:%S").to_string()
}

/// "25 Nov 2026" in New York.
pub fn date(epoch: i64) -> String {
    zoned(epoch).strftime("%-d %b %Y").to_string()
}

/// "25 Nov" in New York.
pub fn day(epoch: i64) -> String {
    zoned(epoch).strftime("%-d %b").to_string()
}

pub fn now() -> i64 {
    norsty_market::clock::wall()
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

/// Price text with sensible decimals.
pub fn fmt_px(p: f64) -> String {
    if p.abs() >= 1000.0 {
        format!("{p:.1}")
    } else if p.abs() >= 1.0 {
        format!("{p:.2}")
    } else {
        format!("{p:.4}")
    }
}

/// A figure in short: 157.0k, 1.20M.
pub fn short(v: f64) -> String {
    if v.abs() >= 1e6 {
        format!("{:.2}M", v / 1e6)
    } else if v.abs() >= 1e3 {
        format!("{:.1}k", v / 1e3)
    } else {
        format!("{v:.0}")
    }
}

/// Bytes: 12 KB, 3.4 MB, 1.20 GB.
pub fn bytes(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{b:.0} B")
    }
}

/// Seconds left as a clock: 05:12:44, 3d 21:20:23.
pub fn left(secs: i64) -> String {
    let s = secs.max(0);
    let clock = format!("{:02}:{:02}:{:02}", s / 3600 % 24, s / 60 % 60, s % 60);
    if s >= 86_400 { format!("{}d {clock}", s / 86_400) } else { clock }
}

/// Shares: whole ones without a fraction, a part of one with two places.
pub fn qty(v: f64) -> String {
    if v.fract().abs() < 1e-6 { format!("{v:.0}") } else { format!("{v:.2}") }
}
