//! What a screen is laid out with: panels, cards, headings, rows, an empty place.

mod card;
mod empty;
mod frame;
mod row;
mod section;

pub use card::card;
pub use empty::{empty, waiting};
pub use frame::{corners, frame, frame_lines, ticks};
pub use row::{fact, field_row, kv};
pub use section::{heading, section};
