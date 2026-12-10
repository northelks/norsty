//! Runtime settings, read from the environment and the repository `.env`.
//!
//! Upper-cased environment variables. Keys are [`SecretString`]: they never show in `Debug`, logs or errors.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use secrecy::{ExposeSecret, SecretString};

/// The pairs of a `.env` file (none when it is missing). A line that does not parse is
/// skipped with a warning that names its variable, never its value: a silent skip once
/// hid a setting whose value had spaces and no quotes.
fn dotenv_pairs(path: &Path) -> Vec<(String, String)> {
    static WARNED: AtomicBool = AtomicBool::new(false);
    let Ok(lines) = dotenvy::from_path_iter(path) else { return Vec::new() };
    let mut pairs = Vec::new();
    for line in lines {
        let skipped = match line {
            Ok(pair) => {
                pairs.push(pair);
                continue;
            }
            Err(dotenvy::Error::LineParse(text, _)) => format!(
                "the line of {} does not parse (a value with spaces needs quotes)",
                text.split('=').next().unwrap_or_default().trim()
            ),
            Err(other) => other.to_string(),
        };
        // Settings load before tracing starts, so the warning goes to stderr, once a process.
        if !WARNED.swap(true, Ordering::Relaxed) {
            eprintln!("warning: {}: {skipped}; skipped", path.display());
        }
    }
    pairs
}

/// An environment variable, unless empty.
pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// Whether a flag variable (`NORSTY_NO_DOTENV`, ...) is set.
pub fn env_set(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

/// Where the repository is: `NORSTY_ROOT`, else the nearest parent of the current
/// directory that holds `Cargo.toml` and `crates/`, else the `workspace` of
/// `norsty.toml`, else the current directory.
pub fn repo_root() -> PathBuf {
    if let Some(r) = env("NORSTY_ROOT") {
        return PathBuf::from(r);
    }
    let mut dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    loop {
        if dir.join("Cargo.toml").is_file() && dir.join("crates").is_dir() {
            return dir;
        }
        if !dir.pop() {
            return crate::conf::conf().workspace().unwrap_or_else(|| PathBuf::from("."));
        }
    }
}

/// The settings every service reads. Build with [`Settings::load`] (environment plus
/// `.env`) or [`Settings::from_env`] (environment only: tests, sandboxes).
#[derive(Debug, Clone)]
pub struct Settings {
    pub root: PathBuf,
    pub data: PathBuf,
    pub app_port: u16,
    /// Alpaca live keys, read only: market data, assets, the live balance.
    pub alpaca_key_id: SecretString,
    pub alpaca_secret: SecretString,
    /// The paper account's key pair (`APCA_API_KEY_ID`, `APCA_API_SECRET_KEY`): since
    /// 2026-11-30 the one Alpaca login of the Terminal, for market data and paper orders.
    pub alpaca_paper_key_id: SecretString,
    pub alpaca_paper_secret: SecretString,
    pub alpaca_trading_url: String,
    /// Paper trading, reached with the OAuth login only.
    pub alpaca_paper_url: String,
    pub alpaca_data_url: String,
    pub data_rpm: u32,
    pub feed: String,
    pub stream_url: String,
    pub stream_symbols: u32,
    pub sec_user_agent: String,
    pub anthropic_api_key: SecretString,
}

impl Settings {
    /// Environment plus the repository `.env` (the environment wins). `NORSTY_NO_DOTENV`
    /// skips the file.
    pub fn load() -> Self {
        let root = repo_root();
        let vars =
            if env_set("NORSTY_NO_DOTENV") { Vec::new() } else { dotenv_pairs(&root.join(".env")) };
        Self::from_pairs(root, vars, true)
    }

    /// `conf`: also read `norsty.toml` (not for [`Settings::from_env`]).
    fn from_pairs(root: PathBuf, file: Vec<(String, String)>, conf: bool) -> Self {
        let empty = crate::conf::ConfFile::default();
        let dc = if conf { crate::conf::conf() } else { &empty };
        let in_file = |k: &str| {
            file.iter()
                .find(|(n, v)| n.eq_ignore_ascii_case(k) && !v.is_empty())
                .map(|(_, v)| v.clone())
        };
        let get = |k: &str| -> Option<String> { env(k).or_else(|| in_file(k)) };
        let num = |k: &str, d: u32| get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
        // The environment, then `.env`, then the macOS Keychain (`crate::keys`).
        let secret = |k: &str| {
            SecretString::from(
                get(k).or_else(|| dc.secret(k)).or_else(|| crate::keys::get(k)).unwrap_or_default(),
            )
        };
        let data = get("NORSTY_DATA")
            .map(PathBuf::from)
            .or_else(|| dc.data())
            .unwrap_or_else(|| root.join("data"));
        Self {
            data,
            app_port: num("NORSTY_APP_PORT", 8765) as u16,
            alpaca_key_id: secret("APCA_LIVE_KEY_ID"),
            alpaca_secret: secret("APCA_LIVE_SECRET_KEY"),
            alpaca_paper_key_id: secret("APCA_API_KEY_ID"),
            alpaca_paper_secret: secret("APCA_API_SECRET_KEY"),
            // The first start keeps the account's host (paper or live) beside its keys.
            alpaca_trading_url: get("APCA_TRADING_URL")
                .or_else(|| crate::keys::get("APCA_TRADING_URL"))
                .unwrap_or_else(|| "https://api.alpaca.markets".into()),
            alpaca_paper_url: get("APCA_PAPER_URL")
                .unwrap_or_else(|| "https://paper-api.alpaca.markets".into()),
            alpaca_data_url: get("APCA_DATA_URL")
                .unwrap_or_else(|| "https://data.alpaca.markets".into()),
            data_rpm: num("NORSTY_DATA_RPM", 180),
            feed: get("NORSTY_FEED").unwrap_or_else(|| "iex".into()),
            stream_url: get("NORSTY_STREAM_URL")
                .unwrap_or_else(|| "wss://stream.data.alpaca.markets/v2".into()),
            stream_symbols: num("NORSTY_STREAM_SYMBOLS", 30),
            sec_user_agent: get("NORSTY_SEC_USER_AGENT").unwrap_or_default(),
            anthropic_api_key: secret("ANTHROPIC_API_KEY"),
            root,
        }
    }

    /// Where each known secret comes from: `env`, `.env`, `keychain` or `missing` (names
    /// only, never values).
    pub fn key_sources() -> Vec<(&'static str, &'static str)> {
        let root = repo_root();
        let file = dotenv_pairs(&root.join(".env"));
        crate::keys::NAMES
            .iter()
            .map(|n| {
                let from = if std::env::var(n).is_ok_and(|v| !v.is_empty()) {
                    "env"
                } else if file.iter().any(|(k, v)| k == n && !v.is_empty()) {
                    ".env"
                } else if crate::keys::get(n).is_some() {
                    "keychain"
                } else {
                    "missing"
                };
                (*n, from)
            })
            .collect()
    }

    /// The secrets of `.env` (for `norsty keys import`).
    pub fn dotenv_secrets() -> Vec<(String, String)> {
        dotenv_pairs(&repo_root().join(".env"))
            .into_iter()
            .filter(|(k, v)| crate::keys::NAMES.contains(&k.as_str()) && !v.is_empty())
            .collect()
    }

    /// The key pair for market data and the paper account: the paper keys, else the live
    /// (read-only) ones; `None` when neither is set.
    pub fn alpaca_keys(&self) -> Option<(String, String)> {
        let pick = |a: &SecretString, b: &SecretString| {
            let (a, b) = (a.expose_secret(), b.expose_secret());
            (!a.is_empty() && !b.is_empty()).then(|| (a.to_string(), b.to_string()))
        };
        pick(&self.alpaca_paper_key_id, &self.alpaca_paper_secret)
            .or_else(|| pick(&self.alpaca_key_id, &self.alpaca_secret))
    }

    /// The trading API that answers for the keys of [`Self::alpaca_keys`]: the paper one
    /// for paper keys (the live URL refuses them, 401), else the live one. Market data
    /// takes either pair at the same data URL.
    #[must_use]
    pub fn alpaca_keys_trading_url(&self) -> &str {
        let paper = !self.alpaca_paper_key_id.expose_secret().is_empty()
            && !self.alpaca_paper_secret.expose_secret().is_empty();
        if paper { &self.alpaca_paper_url } else { &self.alpaca_trading_url }
    }

    /// Whether the Alpaca live data keys are set (the OAuth login works without them).
    pub fn has_alpaca(&self) -> bool {
        !self.alpaca_key_id.expose_secret().is_empty()
            && !self.alpaca_secret.expose_secret().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_never_show_in_debug() {
        let s = Settings::from_pairs(
            PathBuf::from("/r"),
            vec![("APCA_LIVE_SECRET_KEY".into(), "very-secret-value".into())],
            false,
        );
        let shown = format!("{s:?}");
        assert!(!shown.contains("very-secret-value"), "{shown}");
        assert!(shown.contains("REDACTED"));
    }

    #[test]
    fn defaults() {
        let s = Settings::from_pairs(PathBuf::from("/r"), vec![], false);
        assert_eq!(s.data, PathBuf::from("/r/data"));
        assert!(!s.has_alpaca());
    }

    #[test]
    fn a_line_that_does_not_parse_is_skipped_and_the_rest_read() {
        let dir = std::env::temp_dir().join(format!("norsty-dotenv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join(".env");
        std::fs::write(&path, "A=1\nB=two words\nC=\"quoted words\"\n").expect("write");
        let pairs = dotenv_pairs(&path);
        std::fs::remove_dir_all(&dir).expect("clean");
        assert_eq!(
            pairs,
            vec![("A".to_owned(), "1".to_owned()), ("C".to_owned(), "quoted words".to_owned())]
        );
    }
}
