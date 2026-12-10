//! The conformance suite of the Alpaca client, the way a TCK checks a Java runtime: run
//! against the mocked API ([`MockSubject`]), never a real account.
//!
//! A broker shows itself to the suite as a [`Subject`]: fresh handles over one shared
//! state, prices it can be told, every order it holds, and, when it can play them,
//! [`Faults`] (the link cut, a partial fill, a rejection, a halted symbol, the clock off).
//! [`run`] goes through the checks: the shapes ([`checks`]) and above all the order path's
//! invariants over the broker (one order per intent, idempotent client ids, a stop at the
//! broker for every position, no order after a halt, the restart that finds what was sent,
//! closing a position), then the fault drills ([`drills`]). A check that needs a fault
//! the subject cannot play is skipped, not failed.
//!
//! It used to be the crate `norsty_broker_tests` for any broker; with Alpaca the only one it
//! lives here, and [`Subject`] stays so the emulator can be checked by the same suite.

use std::path::Path;

use serde::Serialize;

use crate::contract::BrokerContract;
use norsty_orders::BrokerOrder;
use norsty_orders::limits::Limits;
use norsty_orders::path::{AccountConf, Intent, OrderPath, Venue};
use norsty_orders::{Broker, Side, invariants};

pub mod checks;
pub mod drills;
pub mod subject;

pub use subject::MockSubject;

/// A broker under test.
pub trait Subject: Send + Sync {
    type Broker: BrokerContract + 'static;

    /// The name in the report (`emu`, `null`, `alpaca (mock)`).
    fn name(&self) -> String;
    /// A new handle over the same state: a restart sees what the last handle sent.
    fn broker(&self) -> Self::Broker;
    fn set_price(&self, symbol: &str, price: f64);
    /// Every order the broker holds, open or not, with its legs.
    fn all_orders(&self) -> Vec<BrokerOrder>;
    /// Lets the broker do what it does on its own (the emulator fills on the next quote).
    fn settle(&self) {}
    /// The faults it can play; `None` skips the fault drills.
    fn faults(&self) -> Option<&dyn Faults> {
        None
    }
}

/// Faults a subject can play, all off at the start.
pub trait Faults: Send + Sync {
    /// Every call fails while the link is down.
    fn link(&self, up: bool);
    /// Market orders fill only this share.
    fn partial(&self, share: Option<f64>);
    /// The next order is rejected with this reason.
    fn reject_next(&self, why: &str);
    /// The exchange halts the symbol: orders for it are refused.
    fn halt_symbol(&self, symbol: &str);
    /// The broker's clock runs this far ahead.
    fn clock_offset(&self, ms: i64);
    /// How many orders arrived, accepted or not.
    fn submits(&self) -> usize;
}

/// One check's outcome.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub hypothesis: &'static str,
    pub held: bool,
    /// Not run: the subject cannot play the fault it needs.
    pub skipped: bool,
    /// What was seen, in words.
    pub notes: Vec<String>,
    /// Broken invariants of the journal and the broker afterwards.
    pub broken: Vec<String>,
}

impl Check {
    pub(crate) fn new(
        name: &'static str,
        hypothesis: &'static str,
        held: bool,
        notes: Vec<String>,
        broken: Vec<String>,
    ) -> Self {
        Self { name, hypothesis, held: held && broken.is_empty(), skipped: false, notes, broken }
    }

    pub(crate) fn skipped(name: &'static str, hypothesis: &'static str, why: &str) -> Self {
        Self {
            name,
            hypothesis,
            held: true,
            skipped: true,
            notes: vec![why.to_string()],
            broken: Vec::new(),
        }
    }
}

/// The symbols every check trades and their prices.
pub const PRICES: [(&str, f64); 2] = [("AAPL", 100.0), ("MSFT", 400.0)];

pub(crate) fn limits() -> Limits {
    Limits {
        allowed_symbols: PRICES.iter().map(|(s, _)| s.to_string()).collect(),
        max_order_value: 5_000.0,
        ..Limits::default()
    }
}

/// An entry of ten AAPL at 100 with its stop at 95 and its target at 110.
pub(crate) fn intent(key: &str) -> Intent {
    Intent {
        strategy: "conformance".into(),
        key: key.into(),
        symbol: "AAPL".into(),
        side: Side::Buy,
        qty: 10.0,
        price: 100.0,
        limit_price: None,
        stop_loss: Some(95.0),
        take_profit: Some(110.0),
        trace_id: None,
    }
}

/// An order path over a new handle of the subject, its journal in `dir`.
pub(crate) fn path<S: Subject>(
    s: &S,
    dir: &Path,
    venue: Venue,
) -> Result<OrderPath<S::Broker>, String> {
    for (sym, px) in PRICES {
        s.set_price(sym, px);
    }
    OrderPath::new(AccountConf::new(dir, "conformance", venue, limits()), s.broker())
        .map_err(|e| e.to_string())
}

/// The invariants over the journal and the broker's state.
pub(crate) async fn broken<S: Subject>(s: &S, p: &OrderPath<S::Broker>) -> Vec<String> {
    s.settle();
    invariants::check(
        &p.journal().entries(),
        &s.all_orders(),
        &p.broker().positions().await.unwrap_or_default(),
    )
}

/// Every check, each against a fresh subject from `make` and in a folder of its own under
/// `dir`.
pub async fn run<S, F, Fut>(make: F, dir: &Path) -> Vec<Result<Check, String>>
where
    S: Subject,
    F: Fn() -> Fut,
    Fut: Future<Output = Result<S, String>>,
{
    let mut out = Vec::new();
    for which in Which::ALL {
        let sub = dir.join(which.name().replace(' ', "-"));
        out.push(match make().await {
            Ok(s) => which.run(&s, &sub).await,
            Err(e) => Err(format!("{}: the subject did not start: {e}", which.name())),
        });
    }
    out
}

/// The checks by name, in the order [`run`] goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Shapes,
    ClientId,
    Unsupported,
    OneOrderPerIntent,
    StopAtBroker,
    Halt,
    Restart,
    ClosePosition,
    Activities,
    JournalFull,
    LinkCut,
    ClockOff,
    PartialFill,
    HaltPartial,
    Refusals,
}

impl Which {
    pub const ALL: [Self; 15] = [
        Self::Shapes,
        Self::ClientId,
        Self::Unsupported,
        Self::OneOrderPerIntent,
        Self::StopAtBroker,
        Self::Halt,
        Self::Restart,
        Self::ClosePosition,
        Self::Activities,
        Self::JournalFull,
        Self::LinkCut,
        Self::ClockOff,
        Self::PartialFill,
        Self::HaltPartial,
        Self::Refusals,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Shapes => "shapes",
            Self::ClientId => "client id",
            Self::Unsupported => "unsupported",
            Self::OneOrderPerIntent => "one order per intent",
            Self::StopAtBroker => "stop at the broker",
            Self::Halt => "halt",
            Self::Restart => "restart",
            Self::ClosePosition => "close position",
            Self::Activities => "activities",
            Self::JournalFull => "journal full",
            Self::LinkCut => "link cut",
            Self::ClockOff => "clock off",
            Self::PartialFill => "partial fill",
            Self::HaltPartial => "halt with a partial entry",
            Self::Refusals => "broker refusals",
        }
    }

    pub async fn run<S: Subject>(self, s: &S, dir: &Path) -> Result<Check, String> {
        match self {
            Self::Shapes => checks::shapes(s).await,
            Self::ClientId => checks::client_id(s).await,
            Self::Unsupported => checks::unsupported(s).await,
            Self::OneOrderPerIntent => checks::one_order_per_intent(s, dir).await,
            Self::StopAtBroker => checks::stop_at_broker(s, dir).await,
            Self::Halt => checks::halt(s, dir).await,
            Self::Restart => checks::restart(s, dir).await,
            Self::ClosePosition => checks::close_position(s, dir).await,
            Self::Activities => checks::activities(s, dir).await,
            Self::JournalFull => drills::journal_full(s, dir).await,
            Self::LinkCut => drills::link_cut(s, dir).await,
            Self::ClockOff => drills::clock_off(s, dir).await,
            Self::PartialFill => drills::partial_fill(s, dir).await,
            Self::HaltPartial => drills::halt_partial(s, dir).await,
            Self::Refusals => drills::broker_refusals(s, dir).await,
        }
    }
}
