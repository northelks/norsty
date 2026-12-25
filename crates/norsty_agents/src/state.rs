//! Small state in SQLite: `data/state.db` holds documents by area and key (kept answers,
//! signals to the running host) and append-only logs by area (model calls). Two writers are
//! safe: SQLite locks, a busy writer waits.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

pub fn path(data: &Path) -> PathBuf {
    data.join("state.db")
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS docs (area TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (area, key));
CREATE TABLE IF NOT EXISTS logs (seq INTEGER PRIMARY KEY, area TEXT NOT NULL, t REAL NOT NULL, body TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS logs_area_t ON logs (area, t);
";

/// Tries of [`open_db`] while another connection makes the same file, and the wait between.
const TRIES: u32 = 100;
const PAUSE: Duration = Duration::from_millis(50);

/// The database at `path` with its tables, made when missing; readers and a writer do not
/// wait for each other. SQLite's own wait does not cover the switch to WAL: of two
/// connections that make one file at once, one is refused right away and tries again here.
pub fn open_db(path: &Path, schema: &str) -> rusqlite::Result<Connection> {
    if let Some(folder) = path.parent()
        && let Err(e) = std::fs::create_dir_all(folder)
    {
        return Err(rusqlite::Error::ToSqlConversionFailure(Box::new(e)));
    }
    let c = Connection::open(path)?;
    c.busy_timeout(Duration::from_secs(10))?;
    let mut tries = 0;
    loop {
        match c.execute_batch(&format!("PRAGMA journal_mode = WAL;{schema}")) {
            Err(e)
                if tries < TRIES
                    && e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) =>
            {
                tries += 1;
                std::thread::sleep(PAUSE);
            }
            done => return done.map(|()| c),
        }
    }
}

/// `value` as text with every object's keys sorted, for hashes: whether `serde_json` keeps
/// the written order depends on what the program was built with, a hash must not.
pub fn sorted_text(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
            let sorted: BTreeMap<&String, &Value> = fields.iter().collect();
            let fields: Vec<String> = sorted
                .into_iter()
                .map(|(name, value)| format!("{}:{}", json!(name), sorted_text(value)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(sorted_text).collect();
            format!("[{}]", items.join(","))
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => value.to_string(),
    }
}

#[derive(Debug)]
pub struct State {
    c: Connection,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl State {
    pub fn open(data: &Path) -> Result<Self, String> {
        let c = open_db(&path(data), SCHEMA).map_err(err)?;
        Ok(Self { c })
    }

    pub fn get(&self, area: &str, key: &str) -> Option<Value> {
        let body: String = self
            .c
            .query_row(
                "SELECT body FROM docs WHERE area = ?1 AND key = ?2",
                params![area, key],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()?;
        serde_json::from_str(&body).ok()
    }

    pub fn put(&self, area: &str, key: &str, v: &Value) -> Result<(), String> {
        self.c
            .execute(
                "INSERT OR REPLACE INTO docs (area, key, body) VALUES (?1, ?2, ?3)",
                params![area, key, v.to_string()],
            )
            .map_err(err)?;
        Ok(())
    }

    pub fn remove(&self, area: &str, key: &str) -> Result<bool, String> {
        Ok(self
            .c
            .execute("DELETE FROM docs WHERE area = ?1 AND key = ?2", params![area, key])
            .map_err(err)?
            > 0)
    }

    /// Every document of an area, by key.
    pub fn all(&self, area: &str) -> Vec<(String, Value)> {
        let Ok(mut q) = self.c.prepare("SELECT key, body FROM docs WHERE area = ?1 ORDER BY key")
        else {
            return Vec::new();
        };
        q.query_map([area], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map(|rows| {
                rows.flatten()
                    .filter_map(|(k, b)| Some((k, serde_json::from_str(&b).ok()?)))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn append(&self, area: &str, t: f64, v: &Value) -> Result<(), String> {
        self.c
            .execute(
                "INSERT INTO logs (area, t, body) VALUES (?1, ?2, ?3)",
                params![area, t, v.to_string()],
            )
            .map_err(err)?;
        Ok(())
    }
}
