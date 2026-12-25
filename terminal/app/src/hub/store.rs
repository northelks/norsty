//! The `norsty` command pointed at its store, and the demo store.

/// The `norsty` binary the Terminal starts: the repository's release build, else the one on
/// the PATH.
pub(crate) fn norsty_bin() -> std::path::PathBuf {
    crate::data::paths::norsty_bin()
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

/// A `norsty` command pointed at its store: the demo until the user connects their own
/// Alpaca paper, then theirs. A store named from outside (`NORSTY_DATA`, for checks and
/// screenshots) wins.
pub(crate) fn norsty() -> std::process::Command {
    let mut c = std::process::Command::new(norsty_bin());
    let root = crate::data::paths::cli_root();
    c.current_dir(&root);
    c.env("PATH", crate::data::paths::programs());
    if crate::data::paths::bundled() {
        // In the bundle the CLI's root is ~/.norsty: its store, an optional .env.
        if let Err(e) = std::fs::create_dir_all(&root) {
            eprintln!("cannot make {}: {e}", root.display());
        }
        c.env("NORSTY_ROOT", &root);
    }
    if std::env::var_os("NORSTY_DATA").is_none() && !own_alpaca() {
        c.env("NORSTY_DATA", demo_dir());
    }
    c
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
/// a newer one ships; then the market is built on to the day the demo plays.
pub(crate) fn ensure_demo() {
    if std::env::var_os("NORSTY_DATA").is_some() {
        return;
    }
    let (demo, seed) = (demo_dir(), crate::data::paths::demo_seed());
    let mark = |dir: &std::path::Path| {
        std::fs::metadata(dir.join("runtime/journal.db")).map(|m| m.len().to_string()).ok()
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
    let folder = norsty_proto::params::Folder { dir: demo.display().to_string() };
    let built = crate::feed::call::<norsty_proto::methods::DataDemoEnsure>(&folder)
        .recv_timeout(std::time::Duration::from_secs(600));
    match built {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => eprintln!("demo: {e}"),
        Err(e) => eprintln!("demo: no answer: {e}"),
    }
}
