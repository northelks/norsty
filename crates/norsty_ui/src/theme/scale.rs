//! What the user sets: the font scale, dense rows, the colour-blind palette; and the two
//! registers of the style.

use std::cell::Cell;

use gpui::Hsla;

use super::text_a;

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
