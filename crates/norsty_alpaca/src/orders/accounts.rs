//! Named accounts from `norsty.toml` and what works on them without a broker: the halt,
//! the resume and the journal, so `norsty halt` works with nothing else running.
//!
//! ```toml
//! [accounts.paper]
//! venue = "paper"                     # emu, paper or live (no order goes to live)
//! allowed_symbols = ["AAPL", "MSFT"]  # hard limits (the rest keep their defaults)
//! max_order_value = 1000
//! ```
//!
//! With no `[accounts]` there is one account, `emu`, with the emulated account's limits
//! (`Limits::emu`: any symbol, sized for the strategy runs). A configured account starts
//! from `Limits::default`, which trades nothing until symbols are allowed.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::Deserialize;
use serde_json::json;

use crate::orders::journal::Journal;
use crate::orders::limits::Limits;
use crate::orders::path::{AccountConf, Refusal, Venue, halt_file};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AccountToml {
    #[serde(default = "emu")]
    venue: Venue,
    #[serde(flatten)]
    limits: Limits,
}

fn emu() -> Venue {
    Venue::Emu
}

/// The accounts named in the config (`[accounts.<name>]`), under `<data>/orders/<name>`.
pub fn accounts(
    data: &Path,
    conf: &BTreeMap<String, toml::Value>,
) -> Result<Vec<AccountConf>, String> {
    if conf.is_empty() {
        return Ok(vec![AccountConf::new(data, "emu", Venue::Emu, Limits::emu())]);
    }
    conf.iter()
        .map(|(name, v)| {
            if name.is_empty()
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Err(format!("account name \"{name}\": letters, digits, _ and - only"));
            }
            let a: AccountToml =
                v.clone().try_into().map_err(|e| format!("accounts.{name}: {e}"))?;
            Ok(AccountConf::new(data, name, a.venue, a.limits))
        })
        .collect()
}

/// Finds one account by name.
pub fn find<'a>(all: &'a [AccountConf], name: &str) -> Result<&'a AccountConf, String> {
    all.iter().find(|a| a.name == name).ok_or_else(|| {
        let names: Vec<&str> = all.iter().map(|a| a.name.as_str()).collect();
        format!("no account \"{name}\" (accounts: {})", names.join(", "))
    })
}

pub fn journal(a: &AccountConf) -> std::io::Result<Journal> {
    Journal::open(&a.dir.join("journal.jsonl"))
}

/// The halt's reason when the account is halted.
pub fn halted(a: &AccountConf) -> Option<String> {
    std::fs::read_to_string(a.halt_file()).ok().map(|s| s.trim().to_string())
}

/// Halts the account: the file first (every path reads it before each order), then the
/// journal line. Halting a halted account keeps the first reason.
pub fn halt(a: &AccountConf, reason: &str, at_ms: i64) -> std::io::Result<()> {
    if halted(a).is_none() {
        halt_file(a, reason)?;
    }
    journal(a)?.write("halt", at_ms, json!({"reason": reason}))
}

/// The broker's ids of the orders a halt cancelled.
pub fn cancelled_by_halt(a: &AccountConf) -> std::io::Result<HashSet<String>> {
    let entries = journal(a)?.entries();
    let cancelled = entries.iter().filter(|e| e["kind"] == "cancel" && e["why"] == "halt");
    Ok(cancelled.filter_map(|e| e["id"].as_str().map(str::to_owned)).collect())
}

/// What the user types to lift a halt.
pub fn resume_text(a: &AccountConf) -> String {
    format!("RESUME {}", a.name)
}

/// Lifts the halt when `typed` is exactly `RESUME <account>`.
pub fn resume(a: &AccountConf, typed: &str, at_ms: i64) -> Result<(), Refusal> {
    let want = resume_text(a);
    if typed.trim() != want {
        return Err(Refusal::Other(format!("type \"{want}\" to resume")));
    }
    match std::fs::remove_file(a.halt_file()) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    journal(a)?.write("resume", at_ms, json!({}))?;
    Ok(())
}
