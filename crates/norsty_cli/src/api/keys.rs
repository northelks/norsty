//! The keys: where each is looked up and the file the app writes.
//!
//! A key is read from the environment, then the repository's `.env`, then
//! `~/.norsty/keys.env` (readable by the user only), which is where Settings puts it.
//! Values are never printed.

use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

use crate::api::config::{Files, env};

/// The keys Norsty knows.
pub const NAMES: &[&str] =
    &["APCA_API_KEY_ID", "APCA_API_SECRET_KEY", "APCA_LIVE_KEY_ID", "APCA_LIVE_SECRET_KEY"];

/// The file the app writes keys to.
#[must_use]
pub fn path() -> PathBuf {
    crate::api::conf::home().join(".norsty").join("keys.env")
}

/// Where each known key comes from: `env`, `.env`, `keys.env` or `missing`.
#[must_use]
pub fn sources() -> Vec<(&'static str, &'static str)> {
    let files = Files::load();
    NAMES.iter().map(|name| (*name, source(&files, name))).collect()
}

fn source(files: &Files, name: &str) -> &'static str {
    if env(name).is_some() { "env" } else { files.source(name).unwrap_or("missing") }
}

/// Keeps a key in `~/.norsty/keys.env`. A key that the environment or `.env` sets is
/// refused: theirs would still be the one used.
pub fn set(name: &str, value: &str) -> anyhow::Result<()> {
    anyhow::ensure!(NAMES.contains(&name), "unknown key {name}; known: {}", NAMES.join(", "));
    let value = value.trim();
    anyhow::ensure!(!value.is_empty(), "an empty value");
    anyhow::ensure!(
        value.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '\'' | '"' | '\\' | '#' | '$')),
        "{name}: a key is letters, digits and simple signs"
    );
    match source(&Files::load(), name) {
        "env" => anyhow::bail!("{name} is set in the environment, which wins: change it there"),
        ".env" => {
            anyhow::bail!("{name} is set in the repository's .env, which wins: change it there")
        }
        _ => write(&path(), name, value),
    }
}

/// Replaces or adds one line, through a file beside it, so a crash leaves the old one whole.
fn write(path: &Path, name: &str, value: &str) -> anyhow::Result<()> {
    let old = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let mut lines: Vec<&str> =
        old.lines().filter(|l| l.split('=').next().map(str::trim) != Some(name)).collect();
    let line = format!("{name}={value}");
    lines.push(&line);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let new = path.with_extension("env.new");
    // A leftover would keep its own mode: the mode below is set only on a file it creates.
    if new.exists() {
        std::fs::remove_file(&new)?;
    }
    let mut file =
        std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new)?;
    writeln!(file, "{}", lines.join("\n"))?;
    file.sync_all()?;
    std::fs::rename(&new, path)?;
    Ok(())
}
