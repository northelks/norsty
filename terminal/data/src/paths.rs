//! Where the app finds its parts (stage D5). Inside `Norsty.app` everything ships in
//! `Contents/Resources` (`bin/norsty`, `tickers/`, `skills/`, `demo/`), and the
//! CLI works in `~/.norsty`; run from the repository (`cargo run`), the same parts are the
//! repository's own and the CLI works there, as before.

use std::path::PathBuf;

/// The repository root at build time (`terminal/data/../..`).
const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// `Contents/Resources` of the running bundle, when the app runs from one.
fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let resources = exe.parent()?.parent()?.join("Resources");
    resources.join("bin").join("norsty").is_file().then_some(resources)
}

/// Whether the app runs from `Norsty.app` (and not from the repository).
#[must_use]
pub fn bundled() -> bool {
    bundle().is_some()
}

/// The user's folder of the app: preferences, the demo store, the downloaded store.
#[must_use]
pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".norsty")
}

/// The repository the app was built in.
#[must_use]
pub fn repo() -> PathBuf {
    PathBuf::from(REPO)
}

/// The `norsty` binary: the bundle's, else the repository's release build, else the PATH's.
#[must_use]
pub fn norsty_bin() -> PathBuf {
    if let Some(r) = bundle() {
        return r.join("bin").join("norsty");
    }
    let built = repo().join("target/release/norsty");
    if built.is_file() { built } else { "norsty".into() }
}

/// Where the CLI runs and what it takes as its root (`NORSTY_ROOT`): `~/.norsty` in the
/// bundle (its store `~/.norsty/data`, an optional `~/.norsty/.env`), else the repository.
#[must_use]
pub fn cli_root() -> PathBuf {
    if bundled() { home() } else { repo() }
}

fn part(in_bundle: &str, in_repo: &str) -> PathBuf {
    match bundle() {
        Some(r) => r.join(in_bundle),
        None => repo().join(in_repo),
    }
}

/// The ticker sets (`*.tkrs`).
#[must_use]
pub fn tickers() -> PathBuf {
    part("tickers", "tickers")
}

/// The Claude skills (`<name>/SKILL.md`).
#[must_use]
pub fn skills() -> PathBuf {
    part("skills", ".claude/skills")
}

/// The prepared demo store (the market, its SEC data and the agents' recorded run) that a
/// first start copies to `~/.norsty/demo`: the bundle's, or the repository's `data/demo`
/// (made by `tools/demo.sh`).
#[must_use]
pub fn demo_seed() -> PathBuf {
    part("demo", "data/demo")
}
