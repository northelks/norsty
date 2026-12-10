//! The daily bars of every symbol live in two files: `daily.parquet`, which a download
//! writes whole, and beside it `recent.parquet`, the closed sessions the Terminal fetched
//! since. Adding one symbol's newest bars to the big file meant rewriting all of it (600 MB,
//! seconds a symbol, and racing writers lost each other's rows); the small file takes them
//! under a lock, and the next download folds it into the big one. A bar is in one file
//! only: the recent file keeps the bars after the big file's last bar of their symbol.
//! Readers go through [`scan`] and [`read`], which see both.

use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::pq::{self, Frame, Prune, Result};

/// The recent file beside `daily`.
#[must_use]
pub fn recent_of(daily: &Path) -> PathBuf {
    daily.with_file_name("recent.parquet")
}

/// The daily files that exist, the big one first.
#[must_use]
pub fn files(daily: &Path) -> Vec<PathBuf> {
    [daily.to_path_buf(), recent_of(daily)].into_iter().filter(|p| p.is_file()).collect()
}

/// The newest change to either file: what a cache of daily bars is keyed on.
#[must_use]
pub fn stamp(daily: &Path) -> Option<SystemTime> {
    files(daily).iter().filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok()).max()
}

/// [`pq::scan`] over both files, the big one first. A symbol's bars come in two runs when
/// both files hold it.
pub fn scan(
    daily: &Path,
    cols: Option<&[&str]>,
    prunes: &[Prune],
    mut each: impl FnMut(Frame) -> Result<()>,
) -> Result<()> {
    for path in files(daily) {
        pq::scan(&path, cols, prunes, &mut each)?;
    }
    Ok(())
}

/// [`pq::read`] over both files; an empty frame when neither exists. With both, a bar that
/// is in both (a writer stopped between folding and removing) is kept once, the recent one.
pub fn read(daily: &Path, cols: Option<&[&str]>, prunes: &[Prune]) -> Result<Frame> {
    let paths = files(daily);
    let frame = pq::read_many(&paths, cols, prunes)?;
    let keyed = cols.is_none_or(|c| c.contains(&"symbol") && c.contains(&"ts"));
    Ok(if paths.len() > 1 && keyed { frame.dedup_last(&["symbol", "ts"], &[]) } else { frame })
}

/// One writer of the daily files at a time, across processes (`daily.lock` beside them);
/// released when dropped.
#[derive(Debug)]
#[must_use = "the lock is released when this is dropped"]
pub struct WriteLock {
    _file: File,
}

/// Waits for the daily files' write lock.
pub fn lock(daily: &Path) -> std::io::Result<WriteLock> {
    let path = daily.with_file_name("daily.lock");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(&path)?;
    file.lock()?;
    Ok(WriteLock { _file: file })
}
