//! Small state in SQLite (D3): `data/state.db` holds documents by area and key (an alert,
//! a forward test) and append-only logs by area (alert events, model calls). An area moves
//! here from its JSON files by importing them the first time it is opened ([`State::adopt`])
//! and leaving them in place. Two writers are safe: SQLite locks, a busy writer waits.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

pub fn path(data: &Path) -> PathBuf {
    data.join("state.db")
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
        std::fs::create_dir_all(data).map_err(err)?;
        let c = Connection::open(path(data)).map_err(err)?;
        c.busy_timeout(std::time::Duration::from_secs(10)).map_err(err)?;
        c.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS docs (area TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (area, key));
             CREATE TABLE IF NOT EXISTS logs (seq INTEGER PRIMARY KEY, area TEXT NOT NULL, t REAL NOT NULL, body TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS logs_area_t ON logs (area, t);
             CREATE TABLE IF NOT EXISTS adopted (area TEXT PRIMARY KEY, at INTEGER NOT NULL);",
        )
        .map_err(err)?;
        Ok(Self { c })
    }

    /// Runs `import` once per area (the files of before D3), in one transaction with the
    /// mark that it ran.
    pub fn adopt(
        &mut self,
        area: &str,
        import: impl FnOnce(&mut Importer<'_>),
    ) -> Result<(), String> {
        let done: bool = self
            .c
            .query_row("SELECT EXISTS (SELECT 1 FROM adopted WHERE area = ?1)", [area], |r| {
                r.get(0)
            })
            .map_err(err)?;
        if done {
            return Ok(());
        }
        let tx = self.c.transaction().map_err(err)?;
        let mut im = Importer { tx: &tx, area, error: None };
        import(&mut im);
        if let Some(e) = im.error {
            return Err(e);
        }
        tx.execute("INSERT INTO adopted (area, at) VALUES (?1, strftime('%s','now'))", [area])
            .map_err(err)?;
        tx.commit().map_err(err)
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

    /// An area's log entries after `t`, oldest first, at most `limit`.
    pub fn since(&self, area: &str, t: f64, limit: usize) -> Vec<Value> {
        let Ok(mut q) = self
            .c
            .prepare("SELECT body FROM logs WHERE area = ?1 AND t > ?2 ORDER BY t, seq LIMIT ?3")
        else {
            return Vec::new();
        };
        q.query_map(params![area, t, limit as i64], |r| r.get::<_, String>(0))
            .map(|rows| rows.flatten().filter_map(|b| serde_json::from_str(&b).ok()).collect())
            .unwrap_or_default()
    }

    /// An area's log entries in the order written, `skip` of them passed over.
    pub fn page(&self, area: &str, skip: usize, limit: usize) -> Vec<Value> {
        let Ok(mut q) =
            self.c.prepare("SELECT body FROM logs WHERE area = ?1 ORDER BY seq LIMIT ?2 OFFSET ?3")
        else {
            return Vec::new();
        };
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        q.query_map(params![area, limit, skip as i64], |r| r.get::<_, String>(0))
            .map(|rows| rows.flatten().filter_map(|b| serde_json::from_str(&b).ok()).collect())
            .unwrap_or_default()
    }

    /// Every log entry of an area, oldest first, and the area emptied (what quiet hours
    /// held, sent as one digest).
    pub fn take(&mut self, area: &str) -> Result<Vec<Value>, String> {
        let tx = self.c.transaction().map_err(err)?;
        let rows: Vec<Value> = {
            let mut q =
                tx.prepare("SELECT body FROM logs WHERE area = ?1 ORDER BY seq").map_err(err)?;
            q.query_map([area], |r| r.get::<_, String>(0))
                .map_err(err)?
                .flatten()
                .filter_map(|b| serde_json::from_str(&b).ok())
                .collect()
        };
        tx.execute("DELETE FROM logs WHERE area = ?1", [area]).map_err(err)?;
        tx.commit().map_err(err)?;
        Ok(rows)
    }

    /// An area's newest `limit` log entries, newest first.
    pub fn newest(&self, area: &str, limit: usize) -> Vec<Value> {
        let Ok(mut q) = self
            .c
            .prepare("SELECT body FROM logs WHERE area = ?1 ORDER BY t DESC, seq DESC LIMIT ?2")
        else {
            return Vec::new();
        };
        q.query_map(params![area, limit as i64], |r| r.get::<_, String>(0))
            .map(|rows| rows.flatten().filter_map(|b| serde_json::from_str(&b).ok()).collect())
            .unwrap_or_default()
    }
}

// --- Files of before D3 ----------------------------------------------------------------
//
// A JSON Lines file under `data/` becomes the log `file:<rel>` and a JSON file the document
// `<rel>` of the area `file`, `rel` being the path under `data/` (`agents/state.json`). The
// file is imported the first time it is read or written and left in place.

fn rel_area(rel: &str) -> String {
    format!("file:{rel}")
}

/// The rows of what was the JSON Lines file `data/<rel>`, in the order written.
pub fn lines(data: &Path, rel: &str) -> Vec<Value> {
    let Some(st) = adopted_log(data, rel) else { return Vec::new() };
    st.page(&rel_area(rel), 0, usize::MAX)
}

/// The newest `limit` rows, newest first.
pub fn newest_lines(data: &Path, rel: &str, limit: usize) -> Vec<Value> {
    adopted_log(data, rel).map(|st| st.newest(&rel_area(rel), limit)).unwrap_or_default()
}

/// Adds a row to what was `data/<rel>`.
pub fn add_line(data: &Path, rel: &str, v: &Value) -> Result<(), String> {
    let st = adopted_log(data, rel).ok_or("the state database does not open")?;
    let t = v["at"].as_f64().or_else(|| v["ts"].as_f64()).unwrap_or(0.0);
    st.append(&rel_area(rel), t, v)
}

fn adopted_log(data: &Path, rel: &str) -> Option<State> {
    let mut st = State::open(data)
        .map_err(|e| tracing::warn!(error = %e, rel, "the state database"))
        .ok()?;
    let file = data.join(rel);
    if let Err(e) = st.adopt(&rel_area(rel), |im| {
        for line in std::fs::read_to_string(&file).unwrap_or_default().lines() {
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                let t = v["at"].as_f64().or_else(|| v["ts"].as_f64()).unwrap_or(0.0);
                im.append(t, &v);
            }
        }
    }) {
        tracing::warn!(error = %e, rel, "an old log was not imported");
    }
    Some(st)
}

/// What was the JSON file `data/<rel>`.
pub fn doc(data: &Path, rel: &str) -> Option<Value> {
    adopted_doc(data, rel)?.get("file", rel)
}

/// Writes what was `data/<rel>`.
pub fn put_doc(data: &Path, rel: &str, v: &Value) -> Result<(), String> {
    adopted_doc(data, rel).ok_or("the state database does not open")?.put("file", rel, v)
}

fn adopted_doc(data: &Path, rel: &str) -> Option<State> {
    let mut st = State::open(data)
        .map_err(|e| tracing::warn!(error = %e, rel, "the state database"))
        .ok()?;
    let file = data.join(rel);
    if let Err(e) = st.adopt(&format!("doc:{rel}"), |im| {
        if let Some(v) =
            std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        {
            im.put_to("file", rel, &v);
        }
    }) {
        tracing::warn!(error = %e, rel, "an old file was not imported");
    }
    Some(st)
}

/// The path of `p` under `data`, `/`-separated (for the areas above).
pub fn rel(data: &Path, p: &Path) -> String {
    p.strip_prefix(data)
        .unwrap_or(p)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// What an area's import writes into.
#[derive(Debug)]
pub struct Importer<'a> {
    tx: &'a rusqlite::Transaction<'a>,
    area: &'a str,
    error: Option<String>,
}

impl Importer<'_> {
    pub fn put(&mut self, key: &str, v: &Value) {
        if let Err(e) = self.tx.execute(
            "INSERT OR REPLACE INTO docs (area, key, body) VALUES (?1, ?2, ?3)",
            params![self.area, key, v.to_string()],
        ) {
            self.error.get_or_insert(e.to_string());
        }
    }

    pub fn append(&mut self, t: f64, v: &Value) {
        if let Err(e) = self.tx.execute(
            "INSERT INTO logs (area, t, body) VALUES (?1, ?2, ?3)",
            params![self.area, t, v.to_string()],
        ) {
            self.error.get_or_insert(e.to_string());
        }
    }

    /// A document of another area (an import that fills several).
    pub fn put_to(&mut self, area: &str, key: &str, v: &Value) {
        if let Err(e) = self.tx.execute(
            "INSERT OR REPLACE INTO docs (area, key, body) VALUES (?1, ?2, ?3)",
            params![area, key, v.to_string()],
        ) {
            self.error.get_or_insert(e.to_string());
        }
    }

    /// Every JSON line of a file into the log, its time read from `t_key`.
    pub fn jsonl(&mut self, path: &Path, t_key: &str) {
        for line in std::fs::read_to_string(path).unwrap_or_default().lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
            let t = v[t_key].as_f64().unwrap_or(0.0);
            self.append(t, &v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn documents_logs_and_a_one_time_import() {
        let d = std::env::temp_dir().join(format!("nb-state-{}", std::process::id()));
        let mut s = State::open(&d).expect("open");
        let mut runs = 0;
        for _ in 0..2 {
            s.adopt("alerts", |im| {
                runs += 1;
                im.put("a1", &json!({"id": "a1"}));
                im.append(5.0, &json!({"ts": 5.0}));
            })
            .expect("adopt");
        }
        assert_eq!(runs, 1);
        s.append("alerts", 7.0, &json!({"ts": 7.0})).expect("append");
        assert_eq!(s.since("alerts", 5.0, 10), vec![json!({"ts": 7.0})]);
        assert_eq!(s.newest("alerts", 1), vec![json!({"ts": 7.0})]);
        s.put("alerts", "a2", &json!({"id": "a2"})).expect("put");
        assert_eq!(s.all("alerts").len(), 2);
        assert!(s.remove("alerts", "a1").expect("remove"));
        assert_eq!(s.get("alerts", "a2"), Some(json!({"id": "a2"})));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn old_files_read_through_the_database() {
        let d = std::env::temp_dir().join(format!("nb-state-files-{}", std::process::id()));
        std::fs::create_dir_all(d.join("agents")).expect("dir");
        std::fs::write(d.join("agents/a.jsonl"), "{\"at\": 1}\n{\"at\": 2}\n").expect("log");
        std::fs::write(d.join("agents/state.json"), "{\"x\": 1}").expect("doc");
        assert_eq!(lines(&d, "agents/a.jsonl").len(), 2);
        add_line(&d, "agents/a.jsonl", &json!({"at": 3})).expect("add");
        assert_eq!(newest_lines(&d, "agents/a.jsonl", 1), vec![json!({"at": 3})]);
        assert_eq!(lines(&d, "agents/a.jsonl").len(), 3);
        assert_eq!(doc(&d, "agents/state.json"), Some(json!({"x": 1})));
        put_doc(&d, "agents/state.json", &json!({"x": 2})).expect("put");
        assert_eq!(doc(&d, "agents/state.json"), Some(json!({"x": 2})));
        assert_eq!(rel(&d, &d.join("agents").join("past")), "agents/past");
        std::fs::remove_dir_all(&d).ok();
    }
}
