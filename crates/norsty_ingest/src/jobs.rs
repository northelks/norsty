//! The job list and watermarks in SQLite (`meta/ingest.db`).
//!
//! A job is one resumable unit of the backfill (a symbol-year of 1m bars, a month of news).
//! Jobs run in the order they were planned; a finished job is never repeated, a failed one
//! is retried a few times. Watermarks hold the last complete day of each layer for the
//! daily update.

use std::collections::BTreeMap;
use std::path::Path;

use parking_lot::Mutex;
use rusqlite::{Connection, params};

pub const MAX_ATTEMPTS: i64 = 3;

#[derive(Debug)]
pub struct JobDb {
    con: Mutex<Connection>,
}

fn now() -> String {
    crate::control::now_iso()
}

/// A write that failed is logged: the run goes on and the job is planned or retried again.
fn logged<T>(what: &str, r: rusqlite::Result<T>) -> Option<T> {
    r.map_err(|e| tracing::warn!(target: "norsty::ingest", "jobs: {what}: {e}")).ok()
}

/// (key, item, period)
pub type Job = (String, String, String);

impl JobDb {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(p) = path.parent()
            && let Err(e) = std::fs::create_dir_all(p)
        {
            // Opening the database below then fails with the error that matters.
            tracing::warn!(target: "norsty::ingest", "jobs: {}: {e}", p.display());
        }
        let con = Connection::open(path)?;
        con.busy_timeout(std::time::Duration::from_secs(30))?;
        con.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS jobs (key TEXT PRIMARY KEY, layer TEXT NOT NULL, item TEXT NOT NULL, period TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'pending', rows INTEGER, attempts INTEGER NOT NULL DEFAULT 0, err TEXT, updated TEXT);
             CREATE INDEX IF NOT EXISTS jobs_layer ON jobs (layer, status);
             CREATE TABLE IF NOT EXISTS marks (name TEXT PRIMARY KEY, value TEXT, updated TEXT);",
        )?;
        Ok(Self { con: Mutex::new(con) })
    }

    /// Adds jobs that are not there yet; returns how many were added.
    pub fn plan(&self, layer: &str, items: impl IntoIterator<Item = (String, String)>) -> usize {
        let mut con = self.con.lock();
        let Some(tx) = logged("plan", con.transaction()) else { return 0 };
        let mut n = 0;
        for (item, period) in items {
            n += logged(
                "plan",
                tx.execute(
                    "INSERT OR IGNORE INTO jobs (key, layer, item, period) VALUES (?1, ?2, ?3, ?4)",
                    params![format!("{layer}:{item}:{period}"), layer, item, period],
                ),
            )
            .unwrap_or(0);
        }
        // Nothing was added unless the transaction holds.
        logged("plan", tx.commit()).map_or(0, |()| n)
    }

    pub fn pending(&self, layer: &str) -> Vec<Job> {
        let con = self.con.lock();
        let Ok(mut q) = con.prepare("SELECT key, item, period FROM jobs WHERE layer = ?1 AND (status = 'pending' OR (status = 'error' AND attempts < ?2)) ORDER BY rowid") else { return vec![] };
        q.query_map(params![layer, MAX_ATTEMPTS], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map(|it| it.flatten().collect())
            .unwrap_or_default()
    }

    pub fn all(&self, layer: &str) -> Vec<Job> {
        let con = self.con.lock();
        let Ok(mut q) = con.prepare("SELECT key, item, period FROM jobs WHERE layer = ?1") else {
            return vec![];
        };
        q.query_map(params![layer], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map(|it| it.flatten().collect())
            .unwrap_or_default()
    }

    pub fn done(&self, key: &str, rows: i64) {
        logged(
            "done",
            self.con.lock().execute(
                "UPDATE jobs SET status = ?1, rows = ?2, err = NULL, attempts = attempts + 1, updated = ?3 WHERE key = ?4",
                params![if rows > 0 { "done" } else { "empty" }, rows, now(), key],
            ),
        );
    }

    pub fn fail(&self, key: &str, err: &str) {
        let e: String = err.chars().take(500).collect();
        logged("fail", self.con.lock().execute("UPDATE jobs SET status = 'error', err = ?1, attempts = attempts + 1, updated = ?2 WHERE key = ?3", params![e, now(), key]));
    }

    /// Gives up on a job for good (its moment has passed).
    pub fn skip(&self, key: &str, err: &str) {
        let e: String = err.chars().take(500).collect();
        logged("skip", self.con.lock().execute("UPDATE jobs SET status = 'error', err = ?1, attempts = ?2, updated = ?3 WHERE key = ?4", params![e, MAX_ATTEMPTS, now(), key]));
    }

    pub fn counts(&self, layer: &str) -> BTreeMap<String, i64> {
        let con = self.con.lock();
        let Ok(mut q) =
            con.prepare("SELECT status, count(*) FROM jobs WHERE layer = ?1 GROUP BY 1")
        else {
            return BTreeMap::new();
        };
        q.query_map(params![layer], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map(|it| it.flatten().collect())
            .unwrap_or_default()
    }

    /// Planned and nothing left to do (failed jobs that ran out of attempts count as done).
    pub fn complete(&self, layer: &str) -> bool {
        self.counts(layer).values().sum::<i64>() > 0 && self.pending(layer).is_empty()
    }

    pub fn mark(&self, name: &str) -> Option<String> {
        self.con
            .lock()
            .query_row("SELECT value FROM marks WHERE name = ?1", params![name], |r| {
                r.get::<_, Option<String>>(0)
            })
            .ok()
            .flatten()
    }

    pub fn set_mark(&self, name: &str, value: &str) {
        logged(
            "mark",
            self.con.lock().execute(
                "INSERT OR REPLACE INTO marks (name, value, updated) VALUES (?1, ?2, ?3)",
                params![name, value, now()],
            ),
        );
    }

    pub fn marks(&self) -> BTreeMap<String, (String, String)> {
        let con = self.con.lock();
        let Ok(mut q) = con.prepare("SELECT name, value, updated FROM marks") else {
            return BTreeMap::new();
        };
        q.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                (
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                ),
            ))
        })
        .map(|it| it.flatten().collect())
        .unwrap_or_default()
    }
}
