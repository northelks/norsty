//! Status, pause and stop for the ingest process, shared with the API through two files.
//!
//! - `meta/ingest_status.json` is written by the running process: state, task, progress, a
//!   heartbeat, the last error and a summary of the last run.
//! - `meta/ingest_control.json` is written by the API (the tray menu): `{"mode": "run"}`,
//!   `"pause"` or `"stop"`. The process reads it between requests. `stop` persists, so the
//!   Terminal does not start a run again until someone presses Start.
//! - `meta/ingest.lock` keeps a second process out.

use std::path::{Path, PathBuf};
use std::time::Instant;

use parking_lot::Mutex;
use serde_json::{Map, Value, json};

pub const MODES: [&str; 3] = ["run", "pause", "stop"];
const HEARTBEAT_STALE: i64 = 90;

/// Raised inside a run when someone asked it to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped;

pub fn now_iso() -> String {
    jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// Writes through a temporary file, so a reader never sees half a file.
pub fn write_json(path: &Path, data: &Value) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_file_name(format!(
        ".{}.{}.{:?}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("x"),
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&tmp, serde_json::to_vec_pretty(data)?)?;
    std::fs::rename(&tmp, path)
}

pub fn read_json(path: &Path) -> Map<String, Value> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

#[derive(Debug)]
struct State {
    status: Map<String, Value>,
    last_write: Option<Instant>,
    task_started: Instant,
    task_done0: i64,
}

#[derive(Debug)]
pub struct Control {
    pub status_path: PathBuf,
    pub control_path: PathBuf,
    pub lock_path: PathBuf,
    lock: Mutex<Option<std::fs::File>>,
    st: Mutex<State>,
    /// The process that started this run, when the run must end with it: the Terminal starts
    /// the download and its quit (or crash) stops it (plan 11.13). A parent that exits leaves
    /// the child to init, so a changed parent id means it is gone.
    parent: Option<u32>,
}

impl Control {
    pub fn new(meta: &Path) -> Self {
        Self {
            status_path: meta.join("ingest_status.json"),
            control_path: meta.join("ingest_control.json"),
            lock_path: meta.join("ingest.lock"),
            lock: Mutex::new(None),
            st: Mutex::new(State {
                status: Map::new(),
                last_write: None,
                task_started: Instant::now(),
                task_done0: 0,
            }),
            parent: None,
        }
    }

    pub fn mode(&self) -> String {
        let m = read_json(&self.control_path)
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("run")
            .to_string();
        if MODES.contains(&m.as_str()) { m } else { "run".into() }
    }

    pub fn set_mode(&self, mode: &str) -> Result<(), String> {
        if !MODES.contains(&mode) {
            return Err(format!("unknown mode: {mode}"));
        }
        let mut d = read_json(&self.control_path);
        d.insert("mode".into(), json!(mode));
        d.insert("at".into(), json!(now_iso()));
        write_json(&self.control_path, &Value::Object(d))
            .map_err(|e| format!("{}: {e}", self.control_path.display()))
    }

    pub fn take_refresh(&self) -> Vec<String> {
        let mut d = read_json(&self.control_path);
        let wanted: Vec<String> = d
            .remove("refresh")
            .and_then(|v| v.as_array().cloned())
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(String::from))
            .collect();
        if !wanted.is_empty()
            && let Err(e) = write_json(&self.control_path, &Value::Object(d))
        {
            // The refresh runs now; left in the file it runs once more next time.
            tracing::warn!(target: "norsty::ingest", "{}: {e}", self.control_path.display());
        }
        wanted
    }

    /// Takes the lock for the life of the run; false when another process holds it.
    pub fn acquire(&self) -> bool {
        if let Some(p) = self.lock_path.parent()
            && let Err(e) = std::fs::create_dir_all(p)
        {
            tracing::warn!(target: "norsty::ingest", error = %e, "the lock's folder");
        }
        let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.lock_path)
        else {
            return false;
        };
        // An exclusive advisory lock, released when the file closes.
        let ok = f.try_lock().is_ok();
        if ok {
            *self.lock.lock() = Some(f);
        }
        ok
    }

    pub fn release(&self) {
        self.lock.lock().take();
    }

    pub fn read_status(&self) -> Map<String, Value> {
        read_json(&self.status_path)
    }

    /// Merges fields into the status file; writes at most every two seconds unless forced.
    pub fn status(&self, force: bool, fields: &[(&str, Value)]) {
        let mut st = self.st.lock();
        for (k, v) in fields {
            st.status.insert((*k).to_string(), v.clone());
        }
        st.status.insert("pid".into(), json!(std::process::id()));
        if force || st.last_write.is_none_or(|t| t.elapsed().as_secs_f64() >= 2.0) {
            st.status.insert("heartbeat".into(), json!(now_iso()));
            if let Err(e) = write_json(&self.status_path, &Value::Object(st.status.clone())) {
                tracing::warn!(target: "norsty::ingest", "{}: {e}", self.status_path.display());
            }
            st.last_write = Some(Instant::now());
        }
    }

    pub fn begin(&self) {
        let last = self.read_status().get("last_run").cloned().unwrap_or(Value::Null);
        self.st.lock().status = [
            ("state".to_string(), json!("running")),
            ("started".to_string(), json!(now_iso())),
            ("last_run".to_string(), last),
        ]
        .into_iter()
        .collect();
        self.status(true, &[]);
    }

    /// Progress of the current layer; the ETA comes from the pace since the task began.
    pub fn task(&self, layer: &str, label: &str, done: i64, total: i64) {
        let eta = {
            let mut st = self.st.lock();
            if done == 0 || st.status.get("layer").and_then(Value::as_str) != Some(layer) {
                st.task_started = Instant::now();
                st.task_done0 = done;
            }
            let moved = done - st.task_done0;
            (moved > 0 && total > done).then(|| {
                (st.task_started.elapsed().as_secs_f64() / moved as f64 * (total - done) as f64)
                    as i64
            })
        };
        self.status(
            false,
            &[
                ("layer", json!(layer)),
                ("task", json!(label)),
                ("done", json!(done)),
                ("total", json!(total)),
                ("eta_s", json!(eta)),
            ],
        );
    }

    /// Ends the run when the process that started it exits.
    pub fn stop_with_parent(&mut self) {
        self.parent = Some(std::os::unix::process::parent_id());
    }

    fn parent_gone(&self) -> bool {
        self.parent.is_some_and(|p| std::os::unix::process::parent_id() != p)
    }

    /// Called before every request: keeps the heartbeat, waits while paused, stops.
    pub fn checkpoint(&self) -> Result<(), Stopped> {
        loop {
            if self.parent_gone() {
                return Err(Stopped);
            }
            match self.mode().as_str() {
                "stop" => return Err(Stopped),
                "run" => {
                    let paused = self.st.lock().status.get("state").and_then(Value::as_str)
                        == Some("paused");
                    self.status(
                        paused,
                        &if paused { vec![("state", json!("running"))] } else { vec![] },
                    );
                    return Ok(());
                }
                _ => {
                    let paused = self.st.lock().status.get("state").and_then(Value::as_str)
                        == Some("paused");
                    self.status(!paused, &[("state", json!("paused"))]);
                    std::thread::sleep(std::time::Duration::from_secs(2));
                }
            }
        }
    }

    pub fn finish(&self, state: &str, summary: Map<String, Value>) {
        {
            let mut st = self.st.lock();
            for k in ["layer", "task", "done", "total", "eta_s"] {
                st.status.insert(k.into(), Value::Null);
            }
            st.status.insert("state".into(), json!(state));
            let mut last = Map::new();
            last.insert("finished".into(), json!(now_iso()));
            last.insert("state".into(), json!(state));
            last.extend(summary);
            st.status.insert("last_run".into(), Value::Object(last));
        }
        self.status(true, &[]);
    }
}

/// A running or paused process writes a heartbeat at least every few seconds.
pub fn is_alive(status: &Map<String, Value>) -> bool {
    if !matches!(status.get("state").and_then(Value::as_str), Some("running" | "paused")) {
        return false;
    }
    let Some(beat) = status
        .get("heartbeat")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
    else {
        return false;
    };
    jiff::Timestamp::now().as_second() - beat.as_second() < HEARTBEAT_STALE
}
