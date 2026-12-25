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

mod palette;
mod scale;
mod text;

pub use palette::*;
pub use scale::*;
pub use text::*;

pub use crate::format::*;
