//! `norsty_charts`: one chart core, many renderers (K13).
//!
//! A [`Chart`] is an open spec in serde: panels of marks (lines, areas, candles, P&F
//! columns, markers, horizontal lines, bars) over one shared x axis. [`layout`] turns it
//! into a [`Scene`] for a given size: scales, grid, axes, decimation and hit regions, and
//! a flat list of draw [`Op`]s with colours named by [`Role`], not by value. Renderers only
//! paint ops: the Terminal and the Lab through GPUI (`nt_charts::scene`), SVG here
//! ([`svg::to_svg`]). No GUI toolkit is linked, so the core builds for WASM.

pub mod layout;
pub mod spec;
pub mod svg;

pub use layout::{Anchor, Hit, Op, Paint, PanelGeo, Scene, layout};
pub use spec::{Chart, Mark, Marker, Ohlc, Panel, PnfColumn, Role, XKind, YFmt, YScale};
