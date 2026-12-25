//! `norsty_ui`: Norsty's graphics on GPUI. Of the core it knows only `norsty_market`: bars
//! and New York time (`cargo xtask boundary` checks): components take plain values and callbacks.
//!
//! One component is one file; a screen is put together from them.
//!
//! - [`theme`], [`mod@format`], [`icons`]: the look, and how numbers and times are written.
//! - [`controls`], [`input`]: buttons, switches, tabs, badges, text fields.
//! - [`mod@layout`], [`mod@list`]: panels, cards, headings, rows; a list under named columns.
//! - [`overlay`], [`desk`]: what floats; the windows.
//! - [`mod@code`]: Rust to read, coloured, with a range lit.
//! - [`charts`]: candles with levels and marks, the equity curve, a sparkline.
//! - [`draw`], [`motion`], [`hints`], [`diag`]: painting, tweens, key hints, frame times.

// The root workspace's lints, relaxed where GPUI's own idioms trip them.
#![expect(
    clippy::needless_pass_by_ref_mut,
    missing_debug_implementations,
    clippy::used_underscore_binding,
    clippy::unused_self,
    reason = "GPUI listeners and render helpers take `&mut Window` and `&mut Context` by convention; GPUI views hold entities, tasks and closures that have no Debug; GPUI keeps a running task alive in a `_task` field that is only replaced or dropped; GPUI action handlers are methods with a fixed signature"
)]

pub mod charts;
pub mod code;
pub mod controls;
pub mod desk;
pub mod diag;
pub mod draw;
pub mod format;
pub mod hints;
pub mod icons;
pub mod input;
pub mod layout;
pub mod list;
pub mod motion;
pub mod overlay;
pub mod theme;

pub use charts::spark;
pub use controls::*;
pub use icons::{Icon, icon};
pub use layout::*;
pub use norsty_market::{Bar, Tf};
pub use theme::{Reg, big, body, cap, num};

/// Bind the keys every component needs.
pub fn bind(cx: &mut gpui::App) {
    input::bind(cx);
    overlay::bind(cx);
}

/// A `&'static str` for a key string built at run time (user hotkeys, the
/// control port): GPUI's `KeyBinding::new` and `Keystroke::parse` take only
/// static strings. Each distinct string is leaked once.
pub fn intern(s: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut seen = SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&k) = seen.get(s) {
        return k;
    }
    let k: &'static str = Box::leak(s.to_owned().into_boxed_str());
    seen.insert(k);
    k
}
