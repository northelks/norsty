//! Where an order can go, and whether it may.
//!
//! | venue            | broker | data   | orders                              |
//! |------------------|--------|--------|-------------------------------------|
//! | alpaca_live_emu  | Alpaca | live   | local ledger, emulated fills        |
//! | alpaca_paper_mirror | Alpaca | live | the local copy of Alpaca paper orders |
//! | alpaca_live      | Alpaca | live   | refused: read only (balance, data)  |
//!
//! Alpaca is the only broker.
//! Strategies, agents and tests trade in the own emulator on live data with Alpaca's costs
//! and rules. Old ids still found in agents, strategies and approvals read as the
//! emulator ([`LEGACY`]).

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Venue {
    pub id: &'static str,
    pub broker: &'static str,
    pub name: &'static str,
    /// `emulated` or `live`.
    pub mode: &'static str,
    /// Orders may go here from agents and strategies.
    pub trades: bool,
    pub note: &'static str,
}

pub const VENUES: &[Venue] = &[
    Venue {
        id: "alpaca_live_emu",
        broker: "Alpaca",
        name: "Alpaca live · emulated",
        mode: "emulated",
        trades: true,
        note: "Live Alpaca data; orders kept and filled locally with Alpaca's costs and rules.",
    },
    Venue {
        id: "alpaca_paper_mirror",
        broker: "Alpaca",
        name: "Alpaca paper · mirror",
        mode: "emulated",
        trades: true,
        note: "Every Alpaca paper order again in the local ledger, to set Alpaca's fills against the emulator's.",
    },
    Venue {
        id: "alpaca_live",
        broker: "Alpaca",
        name: "Alpaca live",
        mode: "live",
        trades: false,
        note: "Real money: read only (balance, quotes, bars); orders are not allowed.",
    },
];

pub const DEFAULT: &str = "alpaca_live_emu";

/// Venues that are gone, and where their orders, agents and runs go now.
pub const LEGACY: &[(&str, &str)] = &[("alpaca_paper", "alpaca_live_emu")];

pub fn by_id(id: &str) -> Option<&'static Venue> {
    VENUES.iter().find(|v| v.id == id)
}

pub fn is_emulated(id: &str) -> bool {
    by_id(id).is_some_and(|v| v.mode == "emulated")
}

/// The emulated venues' ids.
pub fn emulated() -> impl Iterator<Item = &'static str> {
    VENUES.iter().filter(|v| v.mode == "emulated").map(|v| v.id)
}

/// The venue id as it is now: an old paper or simulation id becomes its emulator.
pub fn resolve(venue: &str) -> String {
    if venue.is_empty() {
        return DEFAULT.into();
    }
    LEGACY.iter().find(|(old, _)| *old == venue).map_or(venue, |(_, new)| new).to_string()
}

/// The venue if orders may go there, else why not.
pub fn check(venue: &str) -> Result<&'static Venue, String> {
    let id = resolve(venue);
    let Some(v) = by_id(&id) else {
        let ids: Vec<&str> = emulated().collect();
        return Err(format!("unknown venue '{venue}'; one of {}", ids.join(", ")));
    };
    if v.mode == "live" {
        return Err(format!("{}: real live orders are not allowed; use {}_emu", v.name, v.id));
    }
    if !v.trades {
        return Err(format!("{}: orders are not sent from the terminal", v.name));
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn venues_and_checks() {
        assert_eq!(resolve("alpaca_paper"), "alpaca_live_emu");
        assert_eq!(resolve(""), DEFAULT);
        assert!(check("alpaca_live").unwrap_err().contains("real live orders are not allowed"));
        assert!(check("nope").unwrap_err().starts_with("unknown venue 'nope'"));
        assert_eq!(emulated().collect::<Vec<_>>(), ["alpaca_live_emu", "alpaca_paper_mirror"]);
    }
}
