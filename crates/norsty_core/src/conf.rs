//! The settings file of `norsty`: `~/.config/norsty/norsty.toml` (or `NORSTY_CONFIG`).
//!
//! ```toml
//! workspace = "~/Code/norsty"        # the repository: strategies, tickers
//! data = "~/Code/norsty/data"        # the store
//!
//! [secrets]                          # by reference, never the value
//! ANTHROPIC_API_KEY = "keychain"     # the macOS Keychain (the default anyway)
//! APCA_API_KEY_ID = "env:MY_KEY"    # another environment variable
//! APCA_LIVE_KEY_ID = "file:~/.secrets/alpaca_id"   # the first line of a file
//!
//! [accounts.emu]                     # named accounts of the order path (norsty_orders)
//! venue = "emu"                      # emu, paper or live
//! allowed_symbols = ["AAPL", "MSFT"] # hard limits; an empty list trades nothing
//! max_order_value = 1000
//! ```
//!
//! Everything is optional. The environment and the workspace `.env` still win; the file
//! fills what they leave out.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

/// The parsed file.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfFile {
    pub workspace: Option<String>,
    pub data: Option<String>,
    #[serde(default)]
    pub secrets: BTreeMap<String, String>,
    /// Named accounts, read by `norsty_orders::accounts` (venue and hard limits).
    #[serde(default)]
    pub accounts: BTreeMap<String, toml::Value>,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from)
}

/// `~` at the start of a path is the home folder.
pub fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None if p == "~" => home(),
        None => PathBuf::from(p),
    }
}

/// Where the file is.
pub fn path() -> PathBuf {
    std::env::var_os("NORSTY_CONFIG")
        .map_or_else(|| home().join(".config").join("norsty").join("norsty.toml"), PathBuf::from)
}

/// Reads the file at `p`; a missing file is the empty config, a broken one an error.
pub fn read(p: &Path) -> Result<ConfFile, String> {
    match std::fs::read_to_string(p) {
        Ok(s) => toml::from_str(&s).map_err(|e| format!("{}: {e}", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ConfFile::default()),
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

/// The config of this process, read once (a broken file is reported and ignored).
pub fn conf() -> &'static ConfFile {
    static C: OnceLock<ConfFile> = OnceLock::new();
    C.get_or_init(|| {
        read(&path()).unwrap_or_else(|e| {
            eprintln!("norsty.toml ignored: {e}");
            ConfFile::default()
        })
    })
}

impl ConfFile {
    pub fn workspace(&self) -> Option<PathBuf> {
        self.workspace.as_deref().map(expand)
    }

    pub fn data(&self) -> Option<PathBuf> {
        self.data.as_deref().map(expand)
    }

    /// A secret by its reference: `keychain`, `env:NAME` or `file:PATH`. `None` when the
    /// name has no reference or the reference finds nothing.
    pub fn secret(&self, name: &str) -> Option<String> {
        let r = self.secrets.get(name)?.trim();
        let v = if r == "keychain" {
            crate::keys::get(name)
        } else if let Some(var) = r.strip_prefix("env:") {
            std::env::var(var).ok()
        } else if let Some(f) = r.strip_prefix("file:") {
            std::fs::read_to_string(expand(f)).ok().and_then(|s| s.lines().next().map(String::from))
        } else {
            None
        };
        v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}
