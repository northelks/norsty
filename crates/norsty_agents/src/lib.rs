//! The agents: typed LLM functions ([`lfn`]) and the ones Norsty has ([`functions`]), and
//! the runtime that runs them as processes ([`runtime`]).
//!
//! A model remembers what came after a named stock on a date in history. So a function that
//! judges a price gets it blind ([`facts::Facts`]): moves and volumes in percent, as of a
//! bar, with no symbol, no date and no price. Numbers come from code; a function only reads
//! them and says what it makes of them.
//!
//! ```
//! use norsty_agents::runtime::clock::Pace;
//!
//! // A past day run forward ten times faster than the wall.
//! assert_eq!(Pace::parse("10x"), Ok(Pace::Speed(10.0)));
//! ```

pub mod facts;
pub mod functions;
pub mod lfn;
pub mod runtime;
pub mod state;
