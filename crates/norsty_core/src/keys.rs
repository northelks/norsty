//! Keys in the macOS Keychain instead of `.env`.
//!
//! A secret is looked up in the environment, then `.env`, then the Keychain (service
//! `org.norsty`, account = the variable's name). `norsty keys import` copies the secrets of
//! `.env` into the Keychain (the user then removes them from the file); the API reads the
//! Keychain when a key is not in the environment or `.env`. Values are never printed.

/// The Keychain service.
pub const SERVICE: &str = "org.norsty";
/// The secrets the terminal knows.
pub const NAMES: &[&str] = &[
    "APCA_API_KEY_ID",
    "APCA_API_SECRET_KEY",
    "APCA_LIVE_KEY_ID",
    "APCA_LIVE_SECRET_KEY",
    "ANTHROPIC_API_KEY",
];

fn entry(service: &str, name: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(service, name).ok()
}

/// Whether the Keychain is consulted: only with `NORSTY_KEYCHAIN` set (since 2026-12-07
/// keys live in `.env`; every rebuilt binary made macOS ask for the password again).
pub fn enabled() -> bool {
    crate::config::env_set("NORSTY_KEYCHAIN")
}

/// The secret `name` from `service`, if stored.
pub fn get_in(service: &str, name: &str) -> Option<String> {
    entry(service, name)?.get_password().ok().filter(|v| !v.is_empty())
}

/// A secret from the Keychain.
pub fn get(name: &str) -> Option<String> {
    if !enabled() {
        return None;
    }
    get_in(SERVICE, name)
}

pub fn set_in(service: &str, name: &str, value: &str) -> Result<(), String> {
    entry(service, name).ok_or("no keychain entry")?.set_password(value).map_err(|e| e.to_string())
}

pub fn set(name: &str, value: &str) -> Result<(), String> {
    set_in(SERVICE, name, value)
}

pub fn delete_in(service: &str, name: &str) -> Result<(), String> {
    match entry(service, name).ok_or("no keychain entry")?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn delete(name: &str) -> Result<(), String> {
    delete_in(SERVICE, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes, reads and deletes an item in a test service (the user's keys are not touched).
    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore)]
    fn keychain_round_trip() {
        if !enabled() {
            return;
        }
        let svc = "org.norsty.test";
        let name = format!("NB_TEST_{}", std::process::id());
        if set_in(svc, &name, "s3cret").is_err() {
            // A locked or unavailable keychain (CI): nothing to check here.
            return;
        }
        assert_eq!(get_in(svc, &name).as_deref(), Some("s3cret"));
        delete_in(svc, &name).unwrap();
        assert_eq!(get_in(svc, &name), None);
        eprintln!("keychain round trip ok");
    }
}
