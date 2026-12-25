//! Answers kept by (function version, model, input hash), in `data/state.db` (area
//! `lfn.cache`) or in memory. It replaces the old cassettes and agent tapes: one mechanism
//! for record, replay and the cost of re-running a study.

use std::collections::BTreeMap;
use std::path::Path;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::lfn::LfnError;

/// The state database's area of the cache.
pub const AREA: &str = "lfn.cache";

/// Whether a run calls models or only reads what was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Answer from the cache when it holds the input, call the model otherwise.
    Auto,
    /// Only the cache; a miss is an error (runs on history, evals, tests).
    Replay,
    /// Always call the model and keep the answer (a fresh sample).
    Refresh,
}

/// One kept answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub key: String,
    pub function: String,
    pub model: String,
    pub input: serde_json::Value,
    /// The output as checked, JSON.
    pub output: serde_json::Value,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub usd: f64,
    pub ms: u64,
    /// When it was kept (epoch seconds).
    pub at: i64,
}

/// The key of an input: the function's id, the model and the input's hash.
#[must_use]
pub fn key(function: &str, model: &str, input: &serde_json::Value) -> String {
    let mut h = blake3::Hasher::new();
    h.update(function.as_bytes());
    h.update(b"\0");
    h.update(model.as_bytes());
    h.update(b"\0");
    h.update(crate::state::sorted_text(input).as_bytes());
    h.finalize().to_hex()[..32].to_string()
}

enum Store {
    Memory(BTreeMap<String, Entry>),
    State(crate::state::State),
}

/// The cache.
pub struct Cache {
    store: Mutex<Store>,
}

impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match &*self.store.lock() {
            Store::Memory(m) => format!("memory ({})", m.len()),
            Store::State(_) => "state.db".to_owned(),
        };
        f.debug_struct("Cache").field("store", &kind).finish()
    }
}

impl Cache {
    #[must_use]
    pub fn memory() -> Self {
        Self { store: Mutex::new(Store::Memory(BTreeMap::new())) }
    }

    /// The cache in `<data>/state.db`.
    pub fn open(data: &Path) -> Result<Self, LfnError> {
        let state = crate::state::State::open(data).map_err(LfnError::Cache)?;
        Ok(Self { store: Mutex::new(Store::State(state)) })
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<Entry> {
        match &*self.store.lock() {
            Store::Memory(m) => m.get(key).cloned(),
            Store::State(s) => s.get(AREA, key).and_then(|v| serde_json::from_value(v).ok()),
        }
    }

    pub fn put(&self, entry: &Entry) -> Result<(), LfnError> {
        match &mut *self.store.lock() {
            Store::Memory(m) => {
                m.insert(entry.key.clone(), entry.clone());
                Ok(())
            }
            Store::State(s) => {
                let v = serde_json::to_value(entry).map_err(|e| LfnError::Cache(e.to_string()))?;
                s.put(AREA, &entry.key, &v).map_err(LfnError::Cache)
            }
        }
    }

    /// Every kept answer of `function` (`name@version`).
    #[must_use]
    pub fn of(&self, function: &str) -> Vec<Entry> {
        let all: Vec<Entry> = match &*self.store.lock() {
            Store::Memory(m) => m.values().cloned().collect(),
            Store::State(s) => s
                .all(AREA)
                .into_iter()
                .filter_map(|(_, v)| serde_json::from_value(v).ok())
                .collect(),
        };
        all.into_iter().filter(|e| e.function == function).collect()
    }
}
