//! The order journal: one JSON line per step, written and synced before the step's effect
//! (an intent before the send), so a crash leaves a record to reconcile from.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

#[derive(Debug)]
pub struct Journal {
    path: PathBuf,
}

impl Journal {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        Ok(Self { path: path.to_path_buf() })
    }

    /// Appends `{kind, at, ...fields}` and syncs it to disk.
    pub fn write(&self, kind: &str, at_ms: i64, mut fields: Value) -> std::io::Result<()> {
        if !fields.is_object() {
            fields = json!({"value": fields});
        }
        fields["kind"] = json!(kind);
        fields["at"] = json!(at_ms);
        // One write of the whole line: the trading agent, the Terminal and the CLI may write at
        // once, and a line cut into another's would be dropped on reading.
        let line = format!("{fields}\n");
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&self.path)?;
        f.write_all(line.as_bytes())?;
        f.sync_data()
    }

    pub fn entries(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }
}
