//! The settings of this process: the environment, then the repository's `.env`, then
//! `~/.norsty/keys.env` (keys only) and `norsty.toml` (folders and accounts). Keys are
//! [`SecretString`]: they never show in `Debug`, logs or errors.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use norsty_alpaca::{Access, Client};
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

/// Where the repository is: `NORSTY_ROOT`, else the nearest parent of the current
/// directory that holds `Cargo.toml` and `crates/`, else the `workspace` of
/// `norsty.toml`, else the app's folder `~/.norsty` (the installed CLI and the app then
/// share one store), else the current directory.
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
            return crate::api::conf::conf().workspace().unwrap_or_else(app_folder);
        }
    }
}

/// `~/.norsty` once the app has made it, else the current directory.
fn app_folder() -> PathBuf {
    let folder = crate::api::conf::home().join(".norsty");
    if folder.is_dir() { folder } else { PathBuf::from(".") }
}

/// The files that set variables, in the order they win.
#[derive(Debug, Default)]
pub(crate) struct Files(Vec<(&'static str, Vec<(String, String)>)>);

impl Files {
    /// The repository's `.env`, then the app's `keys.env`; neither with `NORSTY_NO_DOTENV`.
    pub(crate) fn load() -> Self {
        if std::env::var_os("NORSTY_NO_DOTENV").is_some() {
            return Self::default();
        }
        let mut kept = dotenv_pairs(&crate::api::keys::path());
        kept.retain(|(name, _)| crate::api::keys::NAMES.contains(&name.as_str()));
        Self(vec![(".env", dotenv_pairs(&repo_root().join(".env"))), ("keys.env", kept)])
    }

    fn find(&self, name: &str) -> Option<(&'static str, &str)> {
        self.0.iter().find_map(|(file, pairs)| {
            pairs.iter().find(|(n, v)| n == name && !v.is_empty()).map(|(_, v)| (*file, v.as_str()))
        })
    }

    /// The file that sets `name`.
    pub(crate) fn source(&self, name: &str) -> Option<&'static str> {
        self.find(name).map(|(file, _)| file)
    }
}

/// The settings every service reads.
#[derive(Debug, Clone)]
pub struct Settings {
    pub root: PathBuf,
    pub data: PathBuf,
    /// Alpaca live keys, read only: market data and the asset list.
    pub alpaca_key_id: SecretString,
    pub alpaca_secret: SecretString,
    /// The paper account's key pair (`APCA_API_KEY_ID`, `APCA_API_SECRET_KEY`): the one
    /// Alpaca login of the Terminal, for market data and paper orders.
    pub alpaca_paper_key_id: SecretString,
    pub alpaca_paper_secret: SecretString,
    pub alpaca_trading_url: String,
    pub alpaca_paper_url: String,
    pub alpaca_data_url: String,
    pub data_rpm: u32,
    pub feed: String,
    pub stream_url: String,
    pub sec_user_agent: String,
}

impl Settings {
    #[must_use]
    pub fn load() -> Self {
        let (root, files, conf) = (repo_root(), Files::load(), crate::api::conf::conf());
        let get = |name: &str| env(name).or_else(|| files.find(name).map(|(_, v)| v.to_owned()));
        let or = |name: &str, default: &str| get(name).unwrap_or_else(|| default.to_owned());
        let secret = |name: &str| SecretString::from(get(name).unwrap_or_default());
        Self {
            data: get("NORSTY_DATA")
                .map(PathBuf::from)
                .or_else(|| conf.data())
                .unwrap_or_else(|| root.join("data")),
            alpaca_key_id: secret("APCA_LIVE_KEY_ID"),
            alpaca_secret: secret("APCA_LIVE_SECRET_KEY"),
            alpaca_paper_key_id: secret("APCA_API_KEY_ID"),
            alpaca_paper_secret: secret("APCA_API_SECRET_KEY"),
            alpaca_trading_url: or("APCA_TRADING_URL", "https://api.alpaca.markets"),
            alpaca_paper_url: or("APCA_PAPER_URL", "https://paper-api.alpaca.markets"),
            alpaca_data_url: or("APCA_DATA_URL", "https://data.alpaca.markets"),
            data_rpm: get("NORSTY_DATA_RPM").and_then(|v| v.parse().ok()).unwrap_or(180),
            feed: or("NORSTY_FEED", "iex"),
            stream_url: or("NORSTY_STREAM_URL", "wss://stream.data.alpaca.markets/v2"),
            sec_user_agent: or("NORSTY_SEC_USER_AGENT", ""),
            root,
        }
    }

    /// The bulk download's end of Alpaca, with the keys of [`Self::alpaca_keys`].
    pub fn alpaca(&self) -> anyhow::Result<Client> {
        let (key, secret) = self.alpaca_keys().ok_or_else(|| {
            anyhow::anyhow!("Alpaca keys are not set (APCA_API_KEY_ID, APCA_API_SECRET_KEY)")
        })?;
        Ok(Client::new(&Access {
            key: &key,
            secret: &secret,
            data_url: &self.alpaca_data_url,
            trading_url: self.alpaca_keys_trading_url(),
            per_minute: self.data_rpm,
        })?)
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
}
