//! The order journal: one JSON line per step, written and synced before the step's effect
//! (an intent before the send), so a crash leaves a record to reconcile from.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

type Hook = std::sync::Arc<dyn Fn(&Value) + Send + Sync>;

pub struct Journal {
    path: PathBuf,
    /// Called with each line after it is on disk.
    pub on_write: Option<Hook>,
}

impl std::fmt::Debug for Journal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Journal").field("path", &self.path).finish_non_exhaustive()
    }
}

impl Journal {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        Ok(Self { path: path.to_path_buf(), on_write: None })
    }

    /// Appends `{kind, at, ...fields}` and syncs it to disk.
    pub fn write(&self, kind: &str, at_ms: i64, mut fields: Value) -> std::io::Result<()> {
        if !fields.is_object() {
            fields = json!({"value": fields});
        }
        fields["kind"] = json!(kind);
        fields["at"] = json!(at_ms);
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&self.path)?;
        writeln!(f, "{fields}")?;
        f.sync_data()?;
        if let Some(h) = &self.on_write {
            h(&fields);
        }
        Ok(())
    }

    pub fn entries(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}
