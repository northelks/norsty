//! The journal: every event of a run in SQLite (`data/runtime/journal.db`), each model call
//! with its request (the function, the model, the input), its answer, its cost and its
//! time. A run replays exactly: [`Journal::cache_of`] gives the answers it got, keyed as the
//! runner keys them, so a replay in [`norsty_lfn::cache::Mode::Replay`] asks no model, and a
//! key the run did not have (the data changed, the prompt changed) is a loud miss.
//!
//! Research steps are cached here too ([`Journal::step`]): by the hash of their inputs (the
//! data version, the commit, the parameters), each result kept with its provenance.

use std::path::Path;
use std::sync::Arc;

use norsty_lfn::cache::{Cache, Entry};
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::runtime::{Event, Runtime};

#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error("journal: {0}")]
    Db(String),
    #[error("journal: {0}")]
    Json(#[from] serde_json::Error),
    #[error("journal: no run {0}")]
    NoRun(String),
}

fn db(e: impl std::fmt::Display) -> JournalError {
    JournalError::Db(e.to_string())
}

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
CREATE TABLE IF NOT EXISTS runs (run TEXT PRIMARY KEY, started_ms INTEGER NOT NULL, ended_ms INTEGER, what TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS events (run TEXT NOT NULL, seq INTEGER NOT NULL, at INTEGER NOT NULL, pid INTEGER NOT NULL, kind TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (run, seq));
CREATE TABLE IF NOT EXISTS steps (key TEXT PRIMARY KEY, name TEXT NOT NULL, provenance TEXT NOT NULL, result TEXT NOT NULL, at INTEGER NOT NULL);
";

/// One run as listed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub run: String,
    pub started_ms: i64,
    pub ended_ms: Option<i64>,
    /// What was run (the host's arguments).
    pub what: serde_json::Value,
    pub events: u64,
    pub calls: u64,
}

/// Where a research step's result came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// The data's version: a digest of the store files read, or their last write.
    pub data_version: String,
    /// The commit of the code.
    pub commit: String,
    pub params: serde_json::Value,
}

/// A step's result and whether it came from the journal.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepResult {
    pub result: serde_json::Value,
    pub provenance: Provenance,
    pub cached: bool,
}

/// The journal.
#[derive(Debug)]
pub struct Journal {
    db: Mutex<Connection>,
}

impl Journal {
    pub fn open(path: &Path) -> Result<Self, JournalError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(db)?;
        }
        let c = Connection::open(path).map_err(db)?;
        c.busy_timeout(std::time::Duration::from_secs(10)).map_err(db)?;
        c.execute_batch(SCHEMA).map_err(db)?;
        Ok(Self { db: Mutex::new(c) })
    }

    pub fn in_memory() -> Result<Self, JournalError> {
        let c = Connection::open_in_memory().map_err(db)?;
        c.execute_batch(SCHEMA).map_err(db)?;
        Ok(Self { db: Mutex::new(c) })
    }

    /// Opens a run; its id.
    pub fn begin(&self, what: &serde_json::Value, started_ms: i64) -> Result<String, JournalError> {
        let c = self.db.lock();
        let n: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM runs WHERE started_ms = ?1",
                params![started_ms],
                |r| r.get(0),
            )
            .map_err(db)?;
        let run = format!("{started_ms}-{n}");
        c.execute(
            "INSERT INTO runs (run, started_ms, what) VALUES (?1, ?2, ?3)",
            params![run, started_ms, what.to_string()],
        )
        .map_err(db)?;
        Ok(run)
    }

    pub fn end(&self, run: &str, ended_ms: i64) -> Result<(), JournalError> {
        self.db
            .lock()
            .execute("UPDATE runs SET ended_ms = ?2 WHERE run = ?1", params![run, ended_ms])
            .map_err(db)?;
        Ok(())
    }

    /// Appends one event to a run.
    pub fn record(&self, run: &str, event: &Event) -> Result<(), JournalError> {
        let body = serde_json::to_value(event)?;
        let kind = body["event"].as_str().unwrap_or("").to_owned();
        let c = self.db.lock();
        c.execute(
            "INSERT INTO events (run, seq, at, pid, kind, body)
             VALUES (?1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM events WHERE run = ?1), ?2, ?3, ?4, ?5)",
            params![
                run,
                event.at(),
                i64::try_from(event.pid().0).unwrap_or(i64::MAX),
                kind,
                body.to_string()
            ],
        )
        .map_err(db)?;
        Ok(())
    }

    /// Writes every event of `rt` into `run` until the runtime drops its subscribers.
    pub fn attach(self: &Arc<Self>, rt: &Runtime, run: &str) -> tokio::task::JoinHandle<()> {
        let mut events = rt.subscribe();
        let (journal, run) = (Arc::clone(self), run.to_owned());
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                if let Err(e) = journal.record(&run, &event) {
                    tracing::error!(error = %e, %run, "an event was not journaled");
                }
            }
        })
    }

    pub fn runs(&self) -> Result<Vec<Run>, JournalError> {
        let c = self.db.lock();
        let mut q = c
            .prepare(
                "SELECT r.run, r.started_ms, r.ended_ms, r.what,
                        (SELECT COUNT(*) FROM events e WHERE e.run = r.run),
                        (SELECT COUNT(*) FROM events e WHERE e.run = r.run AND e.kind = 'call')
                 FROM runs r ORDER BY r.started_ms",
            )
            .map_err(db)?;
        let rows = q
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            })
            .map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            let (run, started_ms, ended_ms, what, events, calls) = row.map_err(db)?;
            out.push(Run {
                run,
                started_ms,
                ended_ms,
                what: serde_json::from_str(&what)?,
                events: u64::try_from(events).unwrap_or(0),
                calls: u64::try_from(calls).unwrap_or(0),
            });
        }
        Ok(out)
    }

    pub fn run(&self, run: &str) -> Result<Run, JournalError> {
        self.runs()?
            .into_iter()
            .find(|r| r.run == run)
            .ok_or_else(|| JournalError::NoRun(run.to_owned()))
    }

    /// A run's events in order.
    pub fn events(&self, run: &str) -> Result<Vec<serde_json::Value>, JournalError> {
        let c = self.db.lock();
        let mut q = c.prepare("SELECT body FROM events WHERE run = ?1 ORDER BY seq").map_err(db)?;
        let rows = q.query_map(params![run], |r| r.get::<_, String>(0)).map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row.map_err(db)?)?);
        }
        Ok(out)
    }

    /// The newest events of every run that say something (no scheduler state changes),
    /// newest first: (run, event). The Terminal's agents log reads this.
    pub fn activity(&self, limit: usize) -> Result<Vec<(String, serde_json::Value)>, JournalError> {
        let c = self.db.lock();
        let mut q = c
            .prepare(
                "SELECT run, body FROM events WHERE kind != 'state'
                 ORDER BY at DESC, seq DESC LIMIT ?1",
            )
            .map_err(db)?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = q
            .query_map(params![limit], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            let (run, body) = row.map_err(db)?;
            out.push((run, serde_json::from_str(&body)?));
        }
        Ok(out)
    }

    /// The name each process of a run was spawned with, by pid.
    pub fn names(&self, run: &str) -> Result<Vec<(u64, String)>, JournalError> {
        let c = self.db.lock();
        let mut q = c
            .prepare("SELECT pid, body FROM events WHERE run = ?1 AND kind = 'spawned'")
            .map_err(db)?;
        let rows = q
            .query_map(params![run], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            let (pid, body) = row.map_err(db)?;
            let event: serde_json::Value = serde_json::from_str(&body)?;
            out.push((
                u64::try_from(pid).unwrap_or(0),
                event["name"].as_str().unwrap_or("").to_owned(),
            ));
        }
        Ok(out)
    }

    /// A run's model calls that answered: (function, key, output), in order.
    pub fn calls(
        &self,
        run: &str,
    ) -> Result<Vec<(String, String, serde_json::Value)>, JournalError> {
        Ok(self
            .events(run)?
            .into_iter()
            .filter(|e| e["event"] == "call" && !e["output"].is_null())
            .map(|e| {
                (
                    e["function"].as_str().unwrap_or("").to_owned(),
                    e["key"].as_str().unwrap_or("").to_owned(),
                    e["output"].clone(),
                )
            })
            .collect())
    }

    /// The answers a run got, as a cache a replay answers from.
    pub fn cache_of(&self, run: &str) -> Result<Cache, JournalError> {
        self.run(run)?;
        let cache = Cache::memory();
        for e in
            self.events(run)?.into_iter().filter(|e| e["event"] == "call" && !e["output"].is_null())
        {
            let entry = Entry {
                key: e["key"].as_str().unwrap_or("").to_owned(),
                function: e["function"].as_str().unwrap_or("").to_owned(),
                model: e["model"].as_str().unwrap_or("").to_owned(),
                input: e["input"].clone(),
                output: e["output"].clone(),
                input_tokens: 0,
                output_tokens: 0,
                usd: e["usd"].as_f64().unwrap_or(0.0),
                ms: e["ms"].as_u64().unwrap_or(0),
                at: e["at"].as_i64().unwrap_or(0) / 1000,
            };
            cache.put(&entry).map_err(db)?;
        }
        Ok(cache)
    }

    /// A research step: the kept result when the same step ran on the same inputs, else
    /// `compute`'s, kept with its provenance.
    pub fn step(
        &self,
        name: &str,
        provenance: &Provenance,
        now_ms: i64,
        compute: impl FnOnce() -> Result<serde_json::Value, String>,
    ) -> Result<StepResult, JournalError> {
        let key = {
            let mut h = blake3::Hasher::new();
            h.update(name.as_bytes());
            h.update(b"\0");
            h.update(serde_json::to_string(provenance)?.as_bytes());
            h.finalize().to_hex()[..32].to_string()
        };
        let kept: Option<String> = self
            .db
            .lock()
            .query_row("SELECT result FROM steps WHERE key = ?1", params![key], |r| r.get(0))
            .optional()
            .map_err(db)?;
        if let Some(result) = kept {
            return Ok(StepResult {
                result: serde_json::from_str(&result)?,
                provenance: provenance.clone(),
                cached: true,
            });
        }
        let result = compute().map_err(JournalError::Db)?;
        self.db
            .lock()
            .execute(
                "INSERT OR REPLACE INTO steps (key, name, provenance, result, at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![key, name, serde_json::to_string(provenance)?, result.to_string(), now_ms],
            )
            .map_err(db)?;
        Ok(StepResult { result, provenance: provenance.clone(), cached: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_runs_once_per_inputs() {
        let j = Journal::in_memory().unwrap();
        let p = Provenance {
            data_version: "d1".into(),
            commit: "c1".into(),
            params: serde_json::json!({"box": 1}),
        };
        let mut runs = 0;
        let first = j
            .step("study", &p, 0, || {
                runs += 1;
                Ok(serde_json::json!(42))
            })
            .unwrap();
        let again = j
            .step("study", &p, 1, || {
                runs += 1;
                Ok(serde_json::json!(0))
            })
            .unwrap();
        assert!(!first.cached && again.cached && again.result == 42);
        let newer = Provenance { data_version: "d2".into(), ..p };
        assert!(
            !j.step("study", &newer, 2, || {
                runs += 1;
                Ok(serde_json::json!(7))
            })
            .unwrap()
            .cached
        );
        assert_eq!(runs, 2);
    }

    #[test]
    fn activity_skips_state_changes_and_comes_newest_first() {
        use crate::{Pid, ProcState};
        let j = Journal::in_memory().unwrap();
        let run = j.begin(&serde_json::json!({"what": "think"}), 0).unwrap();
        let spawned = Event::Spawned {
            pid: Pid(1),
            parent: None,
            name: "researcher".into(),
            group: "research".into(),
            at: 10,
        };
        j.record(&run, &spawned).unwrap();
        j.record(&run, &Event::State { pid: Pid(1), state: ProcState::Sleeping, at: 20 }).unwrap();
        j.record(&run, &Event::Alarm { pid: Pid(1), what: "late".into(), at: 30 }).unwrap();
        let got = j.activity(10).unwrap();
        let kinds: Vec<&str> = got.iter().map(|(_, e)| e["event"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["alarm", "spawned"]);
        assert_eq!(j.names(&run).unwrap(), [(1, "researcher".to_owned())]);
    }
}
