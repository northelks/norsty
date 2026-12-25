//! Where the app finds its parts (stage D5). Inside `Norsty.app` everything ships in
//! `Contents/Resources` (`bin/norsty`, `tickers/`, `demo/`), and the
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

/// The user's folder of the app: preferences, the demo store, the downloaded store, the talks
/// with Claude. `NORSTY_HOME` names another one, for checks and screenshots.
#[must_use]
pub fn home() -> PathBuf {
    if let Some(other) = std::env::var_os("NORSTY_HOME") {
        return other.into();
    }
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".norsty")
}

/// The repository the app was built in.
#[must_use]
pub fn repo() -> PathBuf {
    PathBuf::from(REPO)
}

/// Where the user's programs live beside the system's: an app opened from the Finder gets
/// only the system's folders, and `claude` and `cargo` are in neither.
#[must_use]
pub fn programs() -> std::ffi::OsString {
    let user = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut folders: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    let more = [
        user.join(".local/bin"),
        user.join(".cargo/bin"),
        "/opt/homebrew/opt/rustup/bin".into(),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
    ];
    for folder in more {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    std::env::join_paths(folders).unwrap_or_default()
}

/// The program `name` in [`programs`].
#[must_use]
pub fn program(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&programs()).map(|folder| folder.join(name)).find(|at| at.is_file())
}

/// The `norsty` binary: the bundle's, else the repository's release build, else the PATH's.
/// It hands over by itself to the one with the user's own strategies, once that is built.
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

/// The prepared demo store (the market, its SEC data and the agents' recorded run) that a
/// first start copies to `~/.norsty/demo`: the bundle's, or the repository's `data/demo`
/// (made by `tools/demo.sh`).
#[must_use]
pub fn demo_seed() -> PathBuf {
    part("demo", "data/demo")
}
