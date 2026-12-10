//! `norsty backup` / `restore` (M2): the state that cannot be downloaded again — the
//! emulator's event log, the agents' journals and state, approvals and the version store,
//! runs, the lab's jobs and trial ledger, the LLM journal and cassettes (answers recorded
//! live cannot be made again), research, alerts, the forward test — as one `tar.gz`.
//! Market data, news, filings, indexes and models are left out: the download makes them
//! again with the user's own login.
//!
//! The supervisor (`norsty run`) keeps a daily snapshot in `.norsty/backups`, the last 7.
//! A restore never deletes: what it replaces is moved aside to `<name>.before-restore-<time>`.

use std::path::{Path, PathBuf};

/// What a backup holds, relative to `data/`.
pub const DATA: &[&str] = &[
    "emu",
    "orders",
    "chat",
    "notify",
    "agents",
    "approvals.json",
    "strategies.db",
    "strategies",
    "strategy",
    "runs",
    "lab",
    "llm",
    "state.db",
    "answers",
    "notes",
    "research",
    "alerts",
    "watchlists",
    "forward",
    "manifests",
    "wiki",
    "app.db",
];

/// The local state folder's parts, relative to the repository root.
pub const STATE: &[&str] = &[".norsty/lab", ".norsty/feedback"];

fn stamp() -> String {
    norsty_core::time::zoned(jiff::Timestamp::now().as_second())
        .strftime("%Y%m%d-%H%M%S")
        .to_string()
}

/// Where the daily snapshots go.
pub fn dir(root: &Path) -> PathBuf {
    root.join(".norsty").join("backups")
}

/// Writes a backup into `to` (a folder); its path.
pub fn backup(root: &Path, data: &Path, to: &Path) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(to)?;
    let out = to.join(format!("norsty-backup-{}.tar.gz", stamp()));
    let staging = to.join(format!(".staging-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(staging.join("data"))?;
    std::fs::create_dir_all(staging.join("state"))?;
    // Copy first (a consistent picture of files that are written while we read), then pack.
    let mut parts = Vec::new();
    for p in DATA {
        let src = data.join(p);
        if src.exists() {
            copy(&src, &staging.join("data").join(p))?;
            parts.push(format!("data/{p}"));
        }
    }
    for p in STATE {
        let src = root.join(p);
        if src.exists() {
            copy(&src, &staging.join("state").join(p))?;
            parts.push(format!("state/{p}"));
        }
    }
    std::fs::write(
        staging.join("MANIFEST.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "made": jiff::Timestamp::now().to_string(),
            "version": env!("CARGO_PKG_VERSION"),
            "parts": parts,
        }))?,
    )?;
    let tmp = out.with_extension("partial");
    let st = std::process::Command::new("tar")
        .arg("-czf")
        .arg(&tmp)
        .arg("-C")
        .arg(&staging)
        .arg("MANIFEST.json")
        .args(["data", "state"])
        .status()?;
    let _ = std::fs::remove_dir_all(&staging);
    anyhow::ensure!(st.success(), "tar failed");
    std::fs::rename(&tmp, &out)?;
    Ok(out)
}

/// Unpacks a backup over `data/` and the state folder; what was there is moved aside.
pub fn restore(root: &Path, data: &Path, file: &Path) -> anyhow::Result<Vec<String>> {
    let staging = root.join(".norsty").join(format!(".restore-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)?;
    let st =
        std::process::Command::new("tar").arg("-xzf").arg(file).arg("-C").arg(&staging).status()?;
    anyhow::ensure!(st.success(), "tar could not read {}", file.display());
    anyhow::ensure!(
        staging.join("MANIFEST.json").exists(),
        "{} is not a Norsty backup",
        file.display()
    );
    let when = stamp();
    let mut done = Vec::new();
    for (base, names, dest) in [("data", DATA, data), ("state", STATE, root)] {
        for p in names {
            let src = staging.join(base).join(p);
            if !src.exists() {
                continue;
            }
            let dst = dest.join(p);
            if dst.exists() {
                let aside = PathBuf::from(format!("{}.before-restore-{when}", dst.display()));
                std::fs::rename(&dst, &aside)?;
            }
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::rename(&src, &dst)?;
            done.push(format!("{base}/{p}"));
        }
    }
    let _ = std::fs::remove_dir_all(&staging);
    Ok(done)
}

fn copy(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)?;
        for e in std::fs::read_dir(src)?.flatten() {
            // Older moves aside are not part of the state.
            if e.file_name().to_string_lossy().contains(".before-restore-") {
                continue;
            }
            copy(&e.path(), &dst.join(e.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(p) = dst.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::copy(src, dst).map(|_| ())
    }
}
