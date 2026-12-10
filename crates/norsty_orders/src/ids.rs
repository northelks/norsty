//! Idempotent client order ids: the same intent always gets the same id, so a retry or a
//! restart after a crash cannot send a second order for it (the broker refuses a repeated
//! `client_order_id`, and the path looks the id up before sending).

use sha2::{Digest, Sha256};

/// The prefix of every id the path makes; reconciliation knows its own orders by it.
pub const PREFIX: &str = "nrs-";

/// `nrs-<24 hex>` from the account, the strategy's build (or `manual`) and the intent's key
/// (for a strategy: the bar time and the rule; for a person: the approval id).
pub fn client_id(account: &str, strategy: &str, key: &str) -> String {
    let h = Sha256::digest(format!("{account}\u{1f}{strategy}\u{1f}{key}").as_bytes());
    let hex: String = h.iter().take(12).map(|b| format!("{b:02x}")).collect();
    format!("{PREFIX}{hex}")
}

pub fn ours(client_id: &str) -> bool {
    client_id.starts_with(PREFIX)
}
