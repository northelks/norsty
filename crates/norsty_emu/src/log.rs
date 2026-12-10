//! The event log in SQLite: one append-only table, sequence number → JSON event, written
//! in transactions. Opening it reads nothing; replay reads in order. The file is
//! `data/emu/events.db`.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};

use crate::events::{Event, EventKind};

#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("event log: {0}")]
    Db(String),
    #[error("event log: {0}")]
    Json(#[from] serde_json::Error),
}

fn db<E: std::fmt::Display>(e: E) -> LogError {
    LogError::Db(e.to_string())
}

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS events (
    seq INTEGER PRIMARY KEY,
    t_ms INTEGER NOT NULL,
    event TEXT NOT NULL
);";

/// The append-only log.
#[derive(Debug)]
pub struct EventLog {
    db: Mutex<Connection>,
}

impl EventLog {
    pub fn open(path: &Path) -> Result<Self, LogError> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(db)?;
        }
        let c = Connection::open(path).map_err(db)?;
        // Durable on every commit; WAL so readers do not block.
        c.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL;").map_err(db)?;
        c.busy_timeout(std::time::Duration::from_secs(5)).map_err(db)?;
        c.execute_batch(SCHEMA).map_err(db)?;
        Ok(Self { db: Mutex::new(c) })
    }

    /// A log in memory (the deterministic simulation: thousands of runs, no files).
    pub fn in_memory() -> Result<Self, LogError> {
        let c = Connection::open_in_memory().map_err(db)?;
        c.execute_batch(SCHEMA).map_err(db)?;
        Ok(Self { db: Mutex::new(c) })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Appends events in one transaction; returns them with their sequence numbers.
    pub fn append(&self, t_ms: i64, kinds: Vec<EventKind>) -> Result<Vec<Event>, LogError> {
        let mut c = self.conn();
        let tx = c.transaction().map_err(db)?;
        let last: Option<i64> = tx
            .query_row("SELECT max(seq) FROM events", [], |r| r.get(0))
            .optional()
            .map_err(db)?
            .flatten();
        let first = u64::try_from(last.unwrap_or(0)).unwrap_or(0) + 1;
        let mut out = Vec::with_capacity(kinds.len());
        {
            let mut st = tx
                .prepare("INSERT INTO events (seq, t_ms, event) VALUES (?1, ?2, ?3)")
                .map_err(db)?;
            for (seq, kind) in (first..).zip(kinds) {
                let e = Event { seq, t_ms, kind };
                st.execute(params![
                    i64::try_from(seq).unwrap_or(i64::MAX),
                    t_ms,
                    serde_json::to_string(&e)?
                ])
                .map_err(db)?;
                out.push(e);
            }
        }
        tx.commit().map_err(db)?;
        Ok(out)
    }

    /// Every event in order (`until_ms`: only up to that moment).
    pub fn read(&self, until_ms: Option<i64>) -> Result<Vec<Event>, LogError> {
        let c = self.conn();
        let mut st = c.prepare("SELECT event FROM events ORDER BY seq").map_err(db)?;
        let mut rows = st.query([]).map_err(db)?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().map_err(db)? {
            let s: String = r.get(0).map_err(db)?;
            let e: Event = serde_json::from_str(&s)?;
            if until_ms.is_some_and(|u| e.t_ms > u) {
                break;
            }
            out.push(e);
        }
        Ok(out)
    }

    pub fn len(&self) -> Result<u64, LogError> {
        let last: Option<i64> = self
            .conn()
            .query_row("SELECT max(seq) FROM events", [], |r| r.get(0))
            .optional()
            .map_err(db)?
            .flatten();
        Ok(u64::try_from(last.unwrap_or(0)).unwrap_or(0))
    }

    pub fn is_empty(&self) -> Result<bool, LogError> {
        Ok(self.len()? == 0)
    }

    /// Writes events as they are (their own sequence numbers and times): the one-time import
    /// of the old log. Refused unless this log is empty.
    pub fn import(&self, events: &[Event]) -> Result<usize, LogError> {
        if !self.is_empty()? {
            return Err(LogError::Db("the log is not empty; nothing imported".into()));
        }
        let mut c = self.conn();
        let tx = c.transaction().map_err(db)?;
        {
            let mut st = tx
                .prepare("INSERT INTO events (seq, t_ms, event) VALUES (?1, ?2, ?3)")
                .map_err(db)?;
            for e in events {
                st.execute(params![
                    i64::try_from(e.seq).unwrap_or(i64::MAX),
                    e.t_ms,
                    serde_json::to_string(e)?
                ])
                .map_err(db)?;
            }
        }
        tx.commit().map_err(db)?;
        Ok(events.len())
    }
}

/// The emulator's log under a data root: `emu/events.db`.
pub fn ledger_path(data: &Path) -> Result<std::path::PathBuf, String> {
    Ok(data.join("emu/events.db"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_reads_and_imports_in_order() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("events.db");
        let log = EventLog::open(&p).unwrap();
        assert!(log.is_empty().unwrap());
        let a = log.append(10, vec![EventKind::Expired { id: "a".into() }]).unwrap();
        let b = log.append(20, vec![EventKind::Split { symbol: "X".into(), ratio: 2.0 }]).unwrap();
        assert_eq!((a[0].seq, b[0].seq), (1, 2));
        drop(log);
        let log = EventLog::open(&p).unwrap();
        assert_eq!(log.len().unwrap(), 2);
        assert_eq!(log.read(Some(15)).unwrap().len(), 1);
        let all = log.read(None).unwrap();
        let other = EventLog::in_memory().unwrap();
        assert_eq!(other.import(&all).unwrap(), 2);
        assert_eq!(other.read(None).unwrap(), all);
        assert!(other.import(&all).is_err());
    }
}
