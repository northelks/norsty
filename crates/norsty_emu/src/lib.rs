//! The emulator ledger as an event log (event sourcing).
//!
//! Every order, fill, cancel, trigger, fee, dividend, split and cash change is an
//! [`events::Event`] appended to an append-only SQLite log ([`log::EventLog`]). The book
//! (cash, positions, open orders) is a fold of the events ([`book::Book`]), so any moment
//! replays, the audit is complete, and the backtest player and the live journal are one
//! mechanism. [`ledger::Ledger`] is the command side: it checks a command against the
//! book, appends the events it causes and folds them in.
//!
//! [`emulator::Emulator`] puts Alpaca's account rules, costs, splits and dividends on
//! top and answers in the shapes the API serves. Venues: [`venues`].

pub mod book;
pub mod costs;
pub mod emulator;
pub mod events;
pub mod fmt;
pub mod ledger;
pub mod log;
pub mod rules;
pub mod venues;

pub use book::Book;
pub use events::{Event, EventKind, OrderSpec, OrderType, Role, Side, Tif};
pub use ledger::{Ledger, Quote, Refused};

/// Whether a symbol is a currency pair (EURUSD or EUR/USD); Alpaca trades none.
pub fn fx_like(symbol: &str) -> bool {
    const CODES: &[&str] = &[
        "USD", "EUR", "GBP", "JPY", "CHF", "AUD", "NZD", "CAD", "SEK", "NOK", "DKK", "PLN", "CZK",
        "HUF", "TRY", "ZAR", "MXN", "SGD", "HKD", "CNH", "XAU", "XAG",
    ];
    let (a, b) = match symbol.split_once('/') {
        Some((a, b)) => (a, b),
        None if symbol.len() == 6 && symbol.is_ascii() => symbol.split_at(3),
        None => return false,
    };
    CODES.contains(&a) && CODES.contains(&b)
}
