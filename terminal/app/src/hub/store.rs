//! Which store a call reads, the `norsty` command pointed at it, and the demo store.

use super::*;

/// The `norsty` binary the Terminal starts: the repository's release build, else the one on
/// the PATH.
pub(crate) fn norsty_bin() -> std::path::PathBuf {
    nt_data::paths::norsty_bin()
}

/// Which store a `norsty` call reads (stage D, the MVP): Lab and Agents always show the
/// demo's recorded run; the market and the companies show the demo too until the user
/// connects their own Alpaca paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Store {
    Market,
    Demo,
}

pub(super) static OWN_ALPACA: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Whether the user connected their own Alpaca paper (then the market is real).
pub(crate) fn own_alpaca() -> bool {
    OWN_ALPACA.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn set_own_alpaca(on: bool) {
    OWN_ALPACA.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The demo store: the synthetic market, its SEC data and the agents' recorded run.
pub(crate) fn demo_dir() -> std::path::PathBuf {
    crate::prefs::dir().join("demo")
}

/// The commands of `norsty data` that read the agents' side (Lab and Agents).
pub(super) const DEMO_VIEWS: [&str; 17] = [
    "log",
    "decisions",
    "atlas",
    "ledger",
    "agents",
    "evals",
    "memory",
    "ladder",
    "programs",
    "funnel",
    "program",
    "theses",
    "autonomy",
    "sim",
    "search",
    "scenarios",
    "shadow",
];

/// The store a `norsty data` call goes to.
pub(crate) fn store_of(args: &[String]) -> Store {
    if args.first().is_some_and(|a| DEMO_VIEWS.contains(&a.as_str())) {
        Store::Demo
    } else {
        Store::Market
    }
}

/// A `norsty` command pointed at its store. A store named from outside (`NORSTY_DATA`, for
/// checks and screenshots) wins.
pub(crate) fn norsty(store: Store) -> std::process::Command {
    let mut c = std::process::Command::new(norsty_bin());
    let root = nt_data::paths::cli_root();
    c.current_dir(&root);
    if nt_data::paths::bundled() {
        // In the bundle the CLI's root is ~/.norsty: its store, an optional .env.
        if let Err(e) = std::fs::create_dir_all(&root) {
            eprintln!("cannot make {}: {e}", root.display());
        }
        c.env("NORSTY_ROOT", &root);
    }
    if let Some(dir) = data_dir(store) {
        c.env("NORSTY_DATA", dir);
    }
    c
}

/// The store folder a call to `store` is pointed at, or `None` for the CLI's own choice (its
/// settings, or a `NORSTY_DATA` named from outside).
pub(crate) fn data_dir(store: Store) -> Option<std::path::PathBuf> {
    (std::env::var_os("NORSTY_DATA").is_none() && (store == Store::Demo || !own_alpaca()))
        .then(demo_dir)
}

/// Copies `from` into `to`, folders and files.
pub(super) fn copy_tree(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Makes the demo store current before the feed starts on it: the prepared store (the
/// market, its SEC data, the agents' recorded run) is copied in on the first start or when
/// a newer one ships; then the market is built on to the last closed exchange day.
pub(crate) fn ensure_demo() {
    if std::env::var_os("NORSTY_DATA").is_some() {
        return;
    }
    let (demo, seed) = (demo_dir(), nt_data::paths::demo_seed());
    let mark = |dir: &std::path::Path| {
        std::fs::metadata(dir.join("programs.db")).map(|m| m.len().to_string()).ok()
    };
    let shipped = mark(&seed);
    let have = std::fs::read_to_string(demo.join(".seed")).ok();
    if shipped.is_some() && have != shipped {
        let fresh = (|| -> std::io::Result<()> {
            if demo.exists() {
                std::fs::remove_dir_all(&demo)?;
            }
            copy_tree(&seed, &demo)?;
            std::fs::write(demo.join(".seed"), shipped.as_deref().unwrap_or_default())
        })();
        if let Err(e) = fresh {
            eprintln!("demo: the prepared store did not copy: {e}");
        }
    }
    let built = crate::feed::call(
        Store::Demo,
        "data.demo_ensure",
        json!({ "dir": demo.display().to_string() }),
    )
    .recv_timeout(std::time::Duration::from_secs(600));
    match built {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => eprintln!("demo: {e}"),
        Err(e) => eprintln!("demo: no answer: {e}"),
    }
}
