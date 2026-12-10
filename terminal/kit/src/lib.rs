//! `nt_kit`: Norsty Terminal's look and components on GPUI 0.2.2 (plan 3). No data here:
//! components take plain values and callbacks.

pub mod controls;
pub mod desk;
pub mod diag;
pub mod editor;
pub mod hints;
pub mod hud;
pub mod icons;
pub mod input;
pub mod overlay;
pub mod table;
pub mod theme;

pub use controls::*;
pub use hud::*;
pub use icons::{Icon, icon};
pub use theme::{Reg, big, body, cap, num};

/// Bind the keys every component needs.
pub fn bind(cx: &mut gpui::App) {
    input::bind(cx);
    overlay::bind(cx);
    table::bind(cx);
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
