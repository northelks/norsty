//! LLM functions on Point & Figure (plan L1, the first functions; L7 builds agents on them).
//!
//! An LLM never sees a named symbol on a date in history: it remembers what came after. So
//! every chart goes to a function blind ([`blind::BlindChart`]): tokens, the book's events
//! and the trend, as of a bar, with no symbol, no dates and no prices.
//!
//! The functions, each a narrow [`norsty_lfn::Lfn`] with its golden cases:
//! - [`functions::read_chart`]: which way the chart leans next, with a confidence.
//! - [`functions::classify_pattern`]: the book's pattern at the end of a token string.
//! - [`functions::describe_column`]: the current column in a sentence, and its strength.
//! - [`functions::explain_signal`]: what a signal means here and what would negate it.
//! - [`functions::review_trade`]: a closed trade's card judged, with one lesson.

pub mod blind;
pub mod functions;
