//! The core of the small charts: a [`Chart`] is an open spec in serde, panels of marks (lines,
//! areas, candles, markers, horizontal lines, bars) over one shared x axis. [`mod@layout`] turns
//! it into a [`Scene`] for a given size: scales, grid, axes, decimation and hit regions, and a
//! flat list of draw [`Op`]s with colours named by [`Role`], not by value. It draws nothing
//! itself: [`super::scene`] paints the ops.

pub mod layout;
pub mod spec;

pub use layout::{Anchor, Hit, Op, Paint, PanelGeo, Scene, layout};
pub use spec::{Chart, Mark, Marker, Ohlc, Panel, Role, XKind, YFmt, YScale};
