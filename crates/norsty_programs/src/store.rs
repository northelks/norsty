//! The program store: every version of every program in SQLite, in its canonical text, with
//! the agent that wrote it, the thesis it tests and the version it came from; every gate it
//! went through, with the outcome; and how many held-out checks each family has spent.

use std::path::Path;

use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::gates::{Gate, Outcome};

/// The store's errors.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the program store: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Program(String),
}

/// One version of a program.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stored {
    pub name: String,
    pub version: u32,
    pub source: String,
    pub author: String,
    pub thesis: String,
    /// The version it was changed from, as `name@version`.
    pub parent: Option<String>,
    pub created_ms: i64,
}

impl Stored {
    #[must_use]
    pub fn id(&self) -> String {
        format!("{}@{}", self.name, self.version)
    }
}

/// One gate a version went through.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GateRow {
    pub gate: Gate,
    pub outcome: Outcome,
    pub at_ms: i64,
    pub details: serde_json::Value,
}

/// The store.
#[derive(Debug)]
pub struct Store {
    db: Mutex<Connection>,
}

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
CREATE TABLE IF NOT EXISTS programs (
    name TEXT NOT NULL, version INTEGER NOT NULL, source TEXT NOT NULL, author TEXT NOT NULL,
    thesis TEXT NOT NULL, parent TEXT, created_ms INTEGER NOT NULL, PRIMARY KEY (name, version));
CREATE TABLE IF NOT EXISTS gates (
    name TEXT NOT NULL, version INTEGER NOT NULL, gate TEXT NOT NULL, outcome TEXT NOT NULL,
    at_ms INTEGER NOT NULL, details TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS held_out (family TEXT PRIMARY KEY, tries INTEGER NOT NULL);
";

impl Store {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| StoreError::Program(e.to_string()))?;
        }
        let db = Connection::open(path)?;
        // The CLI and the Terminal write to one store.
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        db.execute_batch(SCHEMA)?;
        db.execute_batch(crate::theses::SCHEMA)?;
        crate::theses::migrate(&db)?;
        Ok(Self { db: Mutex::new(db) })
    }

    pub fn in_memory() -> Result<Self, StoreError> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(SCHEMA)?;
        db.execute_batch(crate::theses::SCHEMA)?;
        crate::theses::migrate(&db)?;
        Ok(Self { db: Mutex::new(db) })
    }

    /// Runs `f` on the database.
    pub(crate) fn with_db<T>(
        &self,
        f: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, StoreError> {
        Ok(f(&self.db.lock())?)
    }

    /// Keeps a new version: the text must check, and its version must be above every version
    /// of its name so far. The text is kept canonical. Its parent is the latest version
    /// before it, if any.
    pub fn submit(
        &self,
        source: &str,
        author: &str,
        thesis: &str,
        now_ms: i64,
    ) -> Result<Stored, StoreError> {
        let program = norsty_dsl::parse(source)
            .map_err(|e| StoreError::Program(norsty_dsl::render(source, &e)))?;
        let canonical =
            norsty_dsl::canonical(source).map_err(|e| StoreError::Program(e.to_string()))?;
        let latest = self.latest(&program.name)?;
        if let Some(latest) = &latest
            && program.version <= latest.version
        {
            return Err(StoreError::Program(format!(
                "{}@{} is kept already: a change is a new version above {}",
                program.name, program.version, latest.version
            )));
        }
        let stored = Stored {
            name: program.name,
            version: program.version,
            source: canonical,
            author: author.to_owned(),
            thesis: thesis.to_owned(),
            parent: latest.map(|l| l.id()),
            created_ms: now_ms,
        };
        self.db.lock().execute(
            "INSERT INTO programs (name, version, source, author, thesis, parent, created_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![stored.name, stored.version, stored.source, stored.author, stored.thesis, stored.parent, stored.created_ms],
        )?;
        Ok(stored)
    }

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Stored> {
        Ok(Stored {
            name: r.get(0)?,
            version: r.get(1)?,
            source: r.get(2)?,
            author: r.get(3)?,
            thesis: r.get(4)?,
            parent: r.get(5)?,
            created_ms: r.get(6)?,
        })
    }

    const COLUMNS: &'static str = "name, version, source, author, thesis, parent, created_ms";

    /// A version, or the latest of a name when `version` is `None`.
    pub fn get(&self, name: &str, version: Option<u32>) -> Result<Option<Stored>, StoreError> {
        match version {
            None => self.latest(name),
            Some(v) => Ok(self
                .db
                .lock()
                .query_row(
                    &format!(
                        "SELECT {} FROM programs WHERE name = ?1 AND version = ?2",
                        Self::COLUMNS
                    ),
                    params![name, v],
                    Self::row,
                )
                .optional()?),
        }
    }

    fn latest(&self, name: &str) -> Result<Option<Stored>, StoreError> {
        Ok(self
            .db
            .lock()
            .query_row(
                &format!(
                    "SELECT {} FROM programs WHERE name = ?1 ORDER BY version DESC LIMIT 1",
                    Self::COLUMNS
                ),
                params![name],
                Self::row,
            )
            .optional()?)
    }

    /// Every version, newest first.
    pub fn list(&self) -> Result<Vec<Stored>, StoreError> {
        let db = self.db.lock();
        let mut st = db.prepare(&format!(
            "SELECT {} FROM programs ORDER BY created_ms DESC, name, version DESC",
            Self::COLUMNS
        ))?;
        let rows = st.query_map([], Self::row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn record(&self, name: &str, version: u32, row: &GateRow) -> Result<(), StoreError> {
        self.db.lock().execute(
            "INSERT INTO gates (name, version, gate, outcome, at_ms, details) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![name, version, row.gate.name(), row.outcome.name(), row.at_ms, row.details.to_string()],
        )?;
        Ok(())
    }

    /// The gates a version went through, in order.
    pub fn gates(&self, name: &str, version: u32) -> Result<Vec<GateRow>, StoreError> {
        let db = self.db.lock();
        let mut st = db.prepare(
            "SELECT gate, outcome, at_ms, details FROM gates WHERE name = ?1 AND version = ?2 ORDER BY rowid",
        )?;
        let rows = st
            .query_map(params![name, version], |r| {
                let (gate, outcome, at_ms, details): (String, String, i64, String) =
                    (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
                Ok((gate, outcome, at_ms, details))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(gate, outcome, at_ms, details)| {
                Some(GateRow {
                    gate: Gate::parse(&gate)?,
                    outcome: Outcome::parse(&outcome)?,
                    at_ms,
                    details: serde_json::from_str(&details).unwrap_or(serde_json::Value::Null),
                })
            })
            .collect())
    }

    /// Held-out checks a family has spent.
    pub fn held_out_tries(&self, family: &str) -> Result<u32, StoreError> {
        Ok(self
            .db
            .lock()
            .query_row("SELECT tries FROM held_out WHERE family = ?1", params![family], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or(0))
    }

    /// Spends one held-out check of a family.
    pub fn spend_held_out(&self, family: &str) -> Result<u32, StoreError> {
        let db = self.db.lock();
        db.execute(
            "INSERT INTO held_out (family, tries) VALUES (?1, 1) ON CONFLICT(family) DO UPDATE SET tries = tries + 1",
            params![family],
        )?;
        Ok(db.query_row("SELECT tries FROM held_out WHERE family = ?1", params![family], |r| {
            r.get(0)
        })?)
    }
}
