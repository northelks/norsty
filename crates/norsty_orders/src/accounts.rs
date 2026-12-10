//! Named accounts from `norsty.toml` and what works on them without a broker: the halt,
//! the resume and the journal (so `norsty halt` works with nothing else running; the order path
//! cancels the account's open entries when it next reconciles).
//!
//! ```toml
//! [accounts.emu]
//! venue = "emu"                       # emu, paper or live
//! allowed_symbols = ["AAPL", "MSFT"]  # hard limits (the rest keep their defaults)
//! max_order_value = 1000
//! ```
//!
//! With no `[accounts]` there is one account, `emu`, with the emulated account's limits
//! (`Limits::emu`: any symbol, sized for the strategy runs). A configured account starts
//! from `Limits::default`, which trades nothing until symbols are allowed.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::journal::Journal;
use crate::limits::Limits;
use crate::path::{AccountConf, Refusal, Venue, halt_file};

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

/// The accounts of this process: `norsty.toml` over the store's folder.
pub fn configured() -> Result<Vec<AccountConf>, String> {
    let s = norsty_core::config::Settings::load();
    accounts(&s.data, &norsty_core::conf::conf().accounts)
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

/// One account as the API and the CLI show it.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub name: String,
    pub venue: Venue,
    pub limits: Limits,
    pub halted: Option<String>,
    pub dir: String,
    /// The journal's last entries, newest last.
    pub recent: Vec<Value>,
}

pub fn status(a: &AccountConf, recent: usize) -> Status {
    let entries = journal(a).map(|j| j.entries()).unwrap_or_default();
    let skip = entries.len().saturating_sub(recent);
    Status {
        name: a.name.clone(),
        venue: a.venue,
        limits: a.limits.clone(),
        halted: halted(a),
        dir: a.dir.display().to_string(),
        recent: entries.into_iter().skip(skip).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_from_the_config() {
        let t: BTreeMap<String, toml::Value> = toml::from_str(
            r#"
            [main]
            venue = "paper"
            allowed_symbols = ["AAPL"]
            max_order_value = 500
            [quiet]
            "#,
        )
        .unwrap();
        let d = Path::new("/d");
        let a = accounts(d, &t).unwrap();
        assert_eq!(a[0].name, "main");
        assert_eq!(a[0].venue, Venue::Paper);
        assert_eq!(a[0].limits.max_order_value, 500.0);
        assert_eq!(a[0].limits.max_daily_loss, Limits::default().max_daily_loss);
        assert_eq!(a[1].venue, Venue::Emu);
        assert!(a[1].limits.allowed_symbols.is_empty());
        assert_eq!(a[0].dir, Path::new("/d/orders/main"));
        let bad: BTreeMap<String, toml::Value> =
            toml::from_str("[x]\nmax_order_valu = 1\n").unwrap();
        assert!(accounts(d, &bad).is_err());
        let def = accounts(d, &BTreeMap::new()).unwrap();
        assert_eq!(def[0].name, "emu");
        assert_eq!(def[0].limits.allowed_symbols, vec!["*".to_string()]);
    }

    #[test]
    fn halt_and_resume_without_a_broker() {
        let dir = tempfile::tempdir().unwrap();
        let a = AccountConf::new(dir.path(), "main", Venue::Emu, Limits::default());
        halt(&a, "first", 1).unwrap();
        halt(&a, "second", 2).unwrap();
        assert_eq!(halted(&a).as_deref(), Some("first"));
        assert!(resume(&a, "RESUME other", 3).is_err());
        resume(&a, " RESUME main ", 4).unwrap();
        assert!(halted(&a).is_none());
        let s = status(&a, 10);
        assert_eq!(s.recent.len(), 3);
        assert_eq!(s.recent[2]["kind"], "resume");
    }
}
