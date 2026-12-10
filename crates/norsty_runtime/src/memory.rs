//! Agent memory (plan L5): facts in SQLite, bitemporal, in scopes with rights, recalled by
//! meaning through a swappable index.
//!
//! Every fact has two times: when it was true in the market (`valid_from..valid_to`) and
//! when the runtime knew it (`known_from..known_to`). A query names both, so a replay as of
//! a bar reads only what was known then, even after the fact was corrected or forgotten.
//! Nothing is updated in place: a correction closes the old row's knowledge and writes new
//! rows, so every past view stays readable.
//!
//! Every change is a [`Change`], which the runtime journals; [`Memory::rebuild`] replays a
//! run's changes into a fresh memory, so memory is a projection of the journal, as the
//! vector index is a projection of SQLite.
//!
//! Consolidation and forgetting are [`Rules`] (a time to live, a cap per subject, equal
//! facts merged), applied by [`Memory::consolidate`], never by a model.
//!
//! Scopes: a group's own memory (`group:<name>`), which only that group reads and writes,
//! and shared memories (`shared:<name>`), which a group reads or writes only with a grant.

use std::collections::BTreeMap;
use std::path::Path;

use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum MemoryError {
    #[error("memory: {0}")]
    Db(String),
    #[error("memory: {0}")]
    Json(#[from] serde_json::Error),
    #[error("memory: the group {group} may not {access:?} {scope}")]
    Denied { group: String, scope: String, access: Access },
    #[error("memory: the recall index: {0}")]
    Recall(String),
}

fn db(e: impl std::fmt::Display) -> MemoryError {
    MemoryError::Db(e.to_string())
}

/// Where a fact lives.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// The calling group's own memory.
    Own,
    /// A memory shared between groups by grants.
    Shared(String),
}

impl Scope {
    /// The scope as stored, for a caller in `group`.
    #[must_use]
    pub fn resolve(&self, group: &str) -> String {
        match self {
            Self::Own => format!("group:{group}"),
            Self::Shared(name) => format!("shared:{name}"),
        }
    }
}

/// What a group may do in a shared scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Read,
    Write,
}

/// A fact as written by a process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewFact {
    /// What it is about: a symbol, a strategy, a function.
    pub subject: String,
    /// Which property of the subject: `trend`, `last_signal`, `note`.
    pub key: String,
    pub value: serde_json::Value,
    /// The fact in words, for recall by meaning.
    pub text: String,
    /// When it became true in the market; the writer's now when `None`.
    pub valid_from: Option<i64>,
}

impl NewFact {
    #[must_use]
    pub fn new(subject: &str, key: &str, value: serde_json::Value, text: &str) -> Self {
        Self {
            subject: subject.to_owned(),
            key: key.to_owned(),
            value,
            text: text.to_owned(),
            valid_from: None,
        }
    }
}

/// A stored fact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fact {
    pub id: u64,
    pub scope: String,
    pub subject: String,
    pub key: String,
    pub value: serde_json::Value,
    pub text: String,
    pub valid_from: i64,
    pub valid_to: Option<i64>,
    pub known_from: i64,
    pub known_to: Option<i64>,
    /// The process that wrote it (`pid name`), or `rules` for consolidation.
    pub source: String,
}

/// One change of memory, as journaled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Change {
    /// A row written.
    Asserted { fact: Fact },
    /// A row no longer known from `at` on (corrected, forgotten or capped).
    Retracted { id: u64, at: i64, why: Why },
}

/// Why a row stopped being known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// A newer value of the same subject and key replaced it.
    Superseded,
    /// A process asked to forget it.
    Forgotten,
    /// Its time to live ran out.
    Expired,
    /// The subject had more facts than the cap.
    Capped,
}

/// Consolidation and forgetting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    /// Facts known for longer than this are forgotten (ms); `None` keeps them.
    pub ttl_ms: Option<i64>,
    /// The most facts known at once per subject in a scope; the oldest go first.
    pub cap_per_subject: usize,
}

impl Default for Rules {
    fn default() -> Self {
        Self { ttl_ms: None, cap_per_subject: 64 }
    }
}

/// Recall by meaning: an index from a fact's text to its id. The index only finds
/// candidates; SQLite decides what was known.
pub trait Recall: Send + Sync + std::fmt::Debug {
    fn put(&self, id: u64, scope: &str, text: &str, known_at: i64) -> Result<(), String>;
    /// The ids nearest to `text` in `scope`, known by `as_of`, best first.
    fn near(
        &self,
        scope: &str,
        text: &str,
        as_of: i64,
        k: usize,
    ) -> Result<Vec<(u64, f32)>, String>;
    /// Whether a persistent index already holds `id` (opening skips it).
    fn has(&self, _id: u64) -> bool {
        false
    }
}

/// The built-in recall index: hashed words and cosine, in memory. Two texts are near when
/// they share words; Qdrant Edge with real embeddings plugs in through [`Recall`].
#[derive(Debug, Default)]
pub struct Words {
    points: Mutex<Vec<(u64, String, i64, Vec<f32>)>>,
}

const WORD_DIM: usize = 256;

fn word_vector(text: &str) -> Vec<f32> {
    let mut v = vec![0f32; WORD_DIM];
    for word in text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1) {
        let h = blake3::hash(word.to_lowercase().as_bytes());
        let slot = usize::from(h.as_bytes()[0]) | (usize::from(h.as_bytes()[1]) << 8);
        v[slot % WORD_DIM] += 1.0;
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        v.iter_mut().for_each(|x| *x /= norm);
    }
    v
}

impl Recall for Words {
    fn put(&self, id: u64, scope: &str, text: &str, known_at: i64) -> Result<(), String> {
        self.points.lock().push((id, scope.to_owned(), known_at, word_vector(text)));
        Ok(())
    }

    fn near(
        &self,
        scope: &str,
        text: &str,
        as_of: i64,
        k: usize,
    ) -> Result<Vec<(u64, f32)>, String> {
        let q = word_vector(text);
        let mut hits: Vec<(u64, f32)> = self
            .points
            .lock()
            .iter()
            .filter(|(_, s, known, _)| s == scope && *known <= as_of)
            .map(|(id, _, _, v)| (*id, v.iter().zip(&q).map(|(a, b)| a * b).sum::<f32>()))
            .filter(|(_, score)| *score > 0.0)
            .collect();
        hits.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        hits.truncate(k);
        Ok(hits)
    }
}

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
CREATE TABLE IF NOT EXISTS facts (
    id INTEGER PRIMARY KEY, scope TEXT NOT NULL, subject TEXT NOT NULL, key TEXT NOT NULL,
    value TEXT NOT NULL, text TEXT NOT NULL,
    valid_from INTEGER NOT NULL, valid_to INTEGER,
    known_from INTEGER NOT NULL, known_to INTEGER,
    source TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS facts_subject ON facts (scope, subject, key);
";

const COLUMNS: &str =
    "id, scope, subject, key, value, text, valid_from, valid_to, known_from, known_to, source";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(Fact, String)> {
    let value: String = r.get(4)?;
    Ok((
        Fact {
            id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
            scope: r.get(1)?,
            subject: r.get(2)?,
            key: r.get(3)?,
            value: serde_json::Value::Null,
            text: r.get(5)?,
            valid_from: r.get(6)?,
            valid_to: r.get(7)?,
            known_from: r.get(8)?,
            known_to: r.get(9)?,
            source: r.get(10)?,
        },
        value,
    ))
}

/// A view of memory: what was known at `known` about what was true at `valid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AsOf {
    pub known: i64,
    pub valid: i64,
}

impl AsOf {
    /// Known and true at the same moment (the usual view).
    #[must_use]
    pub const fn at(ms: i64) -> Self {
        Self { known: ms, valid: ms }
    }
}

/// The memory.
#[derive(Debug)]
pub struct Memory {
    db: Mutex<Connection>,
    recall: Box<dyn Recall>,
    /// Shared scope name → group → access.
    grants: Mutex<BTreeMap<String, BTreeMap<String, Access>>>,
    rules: Rules,
    /// One writer at a time: a change reads ids and rows, then writes, and processes run
    /// on many threads.
    writing: Mutex<()>,
}

impl Memory {
    pub fn open(path: &Path, rules: Rules, recall: Box<dyn Recall>) -> Result<Self, MemoryError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(db)?;
        }
        let c = Connection::open(path).map_err(db)?;
        c.busy_timeout(std::time::Duration::from_secs(10)).map_err(db)?;
        c.execute_batch(SCHEMA).map_err(db)?;
        let memory = Self {
            db: Mutex::new(c),
            recall,
            grants: Mutex::new(BTreeMap::new()),
            rules,
            writing: Mutex::new(()),
        };
        memory.reindex()?;
        Ok(memory)
    }

    pub fn in_memory(rules: Rules) -> Result<Self, MemoryError> {
        let c = Connection::open_in_memory().map_err(db)?;
        c.execute_batch(SCHEMA).map_err(db)?;
        Ok(Self {
            db: Mutex::new(c),
            recall: Box::new(Words::default()),
            grants: Mutex::new(BTreeMap::new()),
            rules,
            writing: Mutex::new(()),
        })
    }

    /// Puts every row into the recall index (it is not kept on disk).
    fn reindex(&self) -> Result<(), MemoryError> {
        for fact in self.all()?.into_iter().filter(|f| !self.recall.has(f.id)) {
            self.recall
                .put(fact.id, &fact.scope, &fact.text, fact.known_from)
                .map_err(MemoryError::Recall)?;
        }
        Ok(())
    }

    /// Lets `group` read or write the shared scope `name` (write includes read).
    pub fn grant(&self, name: &str, group: &str, access: Access) {
        self.grants.lock().entry(name.to_owned()).or_default().insert(group.to_owned(), access);
    }

    /// The stored scope `scope` resolves to for `group`, if `group` may use it so.
    pub fn check(&self, group: &str, scope: &Scope, access: Access) -> Result<String, MemoryError> {
        let resolved = scope.resolve(group);
        let allowed = match scope {
            Scope::Own => true,
            Scope::Shared(name) => self
                .grants
                .lock()
                .get(name)
                .and_then(|g| g.get(group))
                .is_some_and(|granted| *granted >= access),
        };
        if allowed {
            Ok(resolved)
        } else {
            Err(MemoryError::Denied { group: group.to_owned(), scope: resolved, access })
        }
    }

    fn query(&self, sql: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<Fact>, MemoryError> {
        let c = self.db.lock();
        let mut q = c.prepare(sql).map_err(db)?;
        let rows = q.query_map(args, row).map_err(db)?;
        let mut out = Vec::new();
        for r in rows {
            let (mut fact, value) = r.map_err(db)?;
            fact.value = serde_json::from_str(&value)?;
            out.push(fact);
        }
        Ok(out)
    }

    /// Every row, by id.
    pub fn all(&self) -> Result<Vec<Fact>, MemoryError> {
        self.query(&format!("SELECT {COLUMNS} FROM facts ORDER BY id"), &[])
    }

    fn next_id(&self) -> Result<u64, MemoryError> {
        let max: Option<i64> = self
            .db
            .lock()
            .query_row("SELECT MAX(id) FROM facts", [], |r| r.get(0))
            .optional()
            .map_err(db)?
            .flatten();
        Ok(u64::try_from(max.unwrap_or(0)).unwrap_or(0) + 1)
    }

    /// Applies one change (a live write or a replayed one).
    pub fn apply(&self, change: &Change) -> Result<(), MemoryError> {
        match change {
            Change::Asserted { fact } => {
                self.db
                    .lock()
                    .execute(
                        &format!("INSERT INTO facts ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"),
                        params![
                            i64::try_from(fact.id).unwrap_or(i64::MAX),
                            fact.scope,
                            fact.subject,
                            fact.key,
                            fact.value.to_string(),
                            fact.text,
                            fact.valid_from,
                            fact.valid_to,
                            fact.known_from,
                            fact.known_to,
                            fact.source
                        ],
                    )
                    .map_err(db)?;
                self.recall
                    .put(fact.id, &fact.scope, &fact.text, fact.known_from)
                    .map_err(MemoryError::Recall)?;
            }
            Change::Retracted { id, at, why: _ } => {
                self.db
                    .lock()
                    .execute(
                        "UPDATE facts SET known_to = ?2 WHERE id = ?1 AND known_to IS NULL",
                        params![i64::try_from(*id).unwrap_or(i64::MAX), at],
                    )
                    .map_err(db)?;
            }
        }
        Ok(())
    }

    fn apply_all(&self, changes: &[Change]) -> Result<(), MemoryError> {
        changes.iter().try_for_each(|c| self.apply(c))
    }

    /// Writes a fact into the stored scope `scope` at `now`; the changes made. An equal value
    /// already known is merged (no change); a different value of the same subject and key
    /// supersedes it: the old row's knowledge closes and a copy says it held until the new
    /// value's `valid_from`.
    pub fn remember(
        &self,
        scope: &str,
        fact: &NewFact,
        source: &str,
        now: i64,
    ) -> Result<Vec<Change>, MemoryError> {
        let _writing = self.writing.lock();
        let valid_from = fact.valid_from.unwrap_or(now);
        let current = self.current(scope, &fact.subject, Some(&fact.key), now)?;
        if current.iter().any(|f| f.value == fact.value && f.valid_to.is_none()) {
            return Ok(Vec::new());
        }
        let mut changes = Vec::new();
        let mut id = self.next_id()?;
        for old in
            current.into_iter().filter(|f| f.valid_to.is_none() && f.valid_from <= valid_from)
        {
            changes.push(Change::Retracted { id: old.id, at: now, why: Why::Superseded });
            changes.push(Change::Asserted {
                fact: Fact {
                    id,
                    valid_to: Some(valid_from),
                    known_from: now,
                    known_to: None,
                    ..old
                },
            });
            id += 1;
        }
        changes.push(Change::Asserted {
            fact: Fact {
                id,
                scope: scope.to_owned(),
                subject: fact.subject.clone(),
                key: fact.key.clone(),
                value: fact.value.clone(),
                text: fact.text.clone(),
                valid_from,
                valid_to: None,
                known_from: now,
                known_to: None,
                source: source.to_owned(),
            },
        });
        self.apply_all(&changes)?;
        Ok(changes)
    }

    /// Forgets a fact known now; nothing when it is not.
    pub fn forget(&self, scope: &str, id: u64, now: i64) -> Result<Vec<Change>, MemoryError> {
        let _writing = self.writing.lock();
        let known = self.query(
            &format!(
                "SELECT {COLUMNS} FROM facts WHERE id = ?1 AND scope = ?2 AND known_to IS NULL"
            ),
            &[&i64::try_from(id).unwrap_or(i64::MAX), &scope],
        )?;
        let changes: Vec<Change> = known
            .iter()
            .map(|f| Change::Retracted { id: f.id, at: now, why: Why::Forgotten })
            .collect();
        self.apply_all(&changes)?;
        Ok(changes)
    }

    /// The facts of `scope` known at `as_of.known` and true at `as_of.valid`, about
    /// `subject` (and `key`, when given), oldest first.
    pub fn facts(
        &self,
        scope: &str,
        subject: Option<&str>,
        key: Option<&str>,
        as_of: AsOf,
    ) -> Result<Vec<Fact>, MemoryError> {
        let facts = self.query(
            &format!(
                "SELECT {COLUMNS} FROM facts WHERE scope = ?1
                 AND known_from <= ?2 AND (known_to IS NULL OR known_to > ?2)
                 AND valid_from <= ?3 AND (valid_to IS NULL OR valid_to > ?3)
                 ORDER BY known_from, id"
            ),
            &[&scope, &as_of.known, &as_of.valid],
        )?;
        Ok(facts
            .into_iter()
            .filter(|f| subject.is_none_or(|s| f.subject == s) && key.is_none_or(|k| f.key == k))
            .collect())
    }

    /// The rows of a subject known at `now`, whatever their valid time.
    fn current(
        &self,
        scope: &str,
        subject: &str,
        key: Option<&str>,
        now: i64,
    ) -> Result<Vec<Fact>, MemoryError> {
        Ok(self
            .query(
                &format!(
                    "SELECT {COLUMNS} FROM facts WHERE scope = ?1 AND subject = ?2
                     AND known_from <= ?3 AND (known_to IS NULL OR known_to > ?3) ORDER BY known_from, id"
                ),
                &[&scope, &subject, &now],
            )?
            .into_iter()
            .filter(|f| key.is_none_or(|k| f.key == k))
            .collect())
    }

    /// The facts nearest in meaning to `text`, as of `as_of`.
    pub fn recall(
        &self,
        scope: &str,
        text: &str,
        as_of: AsOf,
        k: usize,
    ) -> Result<Vec<(Fact, f32)>, MemoryError> {
        let visible = self.facts(scope, None, None, as_of)?;
        // The index may hold rows retracted since; ask for more and keep the visible ones.
        let hits = self
            .recall
            .near(scope, text, as_of.known, k.saturating_mul(4).max(8))
            .map_err(MemoryError::Recall)?;
        Ok(hits
            .into_iter()
            .filter_map(|(id, score)| {
                visible.iter().find(|f| f.id == id).map(|f| (f.clone(), score))
            })
            .take(k)
            .collect())
    }

    /// The rules at `now`: facts past their time to live expire, a subject over the cap
    /// loses its oldest facts. The changes made.
    pub fn consolidate(&self, now: i64) -> Result<Vec<Change>, MemoryError> {
        let _writing = self.writing.lock();
        let known = self.query(
            &format!("SELECT {COLUMNS} FROM facts WHERE known_from <= ?1 AND known_to IS NULL ORDER BY known_from, id"),
            &[&now],
        )?;
        let mut changes = Vec::new();
        let mut left: BTreeMap<(String, String), Vec<&Fact>> = BTreeMap::new();
        for fact in &known {
            if self.rules.ttl_ms.is_some_and(|ttl| fact.known_from + ttl <= now) {
                changes.push(Change::Retracted { id: fact.id, at: now, why: Why::Expired });
            } else {
                left.entry((fact.scope.clone(), fact.subject.clone())).or_default().push(fact);
            }
        }
        for facts in left.values() {
            let over = facts.len().saturating_sub(self.rules.cap_per_subject);
            changes.extend(facts.iter().take(over).map(|f| Change::Retracted {
                id: f.id,
                at: now,
                why: Why::Capped,
            }));
        }
        self.apply_all(&changes)?;
        Ok(changes)
    }

    /// A fresh in-memory memory with a journal's memory changes replayed in order.
    pub fn rebuild(events: &[serde_json::Value], rules: Rules) -> Result<Self, MemoryError> {
        let memory = Self::in_memory(rules)?;
        for event in events.iter().filter(|e| e["event"] == "memory") {
            let change: Change = serde_json::from_value(event["change"].clone())?;
            memory.apply(&change)?;
        }
        Ok(memory)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn writers_on_many_threads_never_share_an_id() {
        let memory = std::sync::Arc::new(Memory::in_memory(Rules::default()).unwrap());
        let writers: Vec<_> = (0..8)
            .map(|t| {
                let memory = std::sync::Arc::clone(&memory);
                std::thread::spawn(move || {
                    for i in 0..50 {
                        let fact = NewFact::new(&format!("S{t}"), &format!("k{i}"), json!(i), "x");
                        memory.remember("group:g", &fact, "test", 1).unwrap();
                    }
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        assert_eq!(memory.all().unwrap().len(), 400);
    }

    #[test]
    fn a_correction_keeps_the_past_view() {
        let m = Memory::in_memory(Rules::default()).unwrap();
        let s = "group:watch";
        m.remember(s, &NewFact::new("SPY", "trend", json!("up"), "SPY trend up"), "1 w", 100)
            .unwrap();
        assert!(
            m.remember(s, &NewFact::new("SPY", "trend", json!("up"), "SPY trend up"), "1 w", 150)
                .unwrap()
                .is_empty()
        );
        m.remember(s, &NewFact::new("SPY", "trend", json!("down"), "SPY trend down"), "1 w", 200)
            .unwrap();
        let value = |known, valid| {
            m.facts(s, Some("SPY"), Some("trend"), AsOf { known, valid })
                .unwrap()
                .iter()
                .map(|f| f.value.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(value(50, 50), Vec::<serde_json::Value>::new(), "nothing before it was known");
        assert_eq!(value(150, 150), vec![json!("up")]);
        assert_eq!(value(250, 250), vec![json!("down")]);
        assert_eq!(value(250, 150), vec![json!("up")], "known now: it was up then");
        assert_eq!(value(150, 250), vec![json!("up")], "known then: it was up, still");
    }

    #[test]
    fn rules_forget_and_cap_and_rights_hold() {
        let m = Memory::in_memory(Rules { ttl_ms: Some(1000), cap_per_subject: 2 }).unwrap();
        let s = "group:g";
        for (i, key) in ["a", "b", "c"].iter().enumerate() {
            m.remember(s, &NewFact::new("X", key, json!(i), key), "p", i as i64 * 10).unwrap();
        }
        let capped = m.consolidate(100).unwrap();
        assert_eq!(capped.len(), 1);
        assert_eq!(m.facts(s, Some("X"), None, AsOf::at(100)).unwrap().len(), 2);
        assert_eq!(
            m.facts(s, Some("X"), None, AsOf::at(50)).unwrap().len(),
            3,
            "the past still has all three"
        );
        m.consolidate(5_000).unwrap();
        assert!(m.facts(s, None, None, AsOf::at(5_000)).unwrap().is_empty(), "expired");

        assert!(m.check("g", &Scope::Shared("desk".into()), Access::Read).is_err());
        m.grant("desk", "g", Access::Read);
        assert!(m.check("g", &Scope::Shared("desk".into()), Access::Read).is_ok());
        assert!(m.check("g", &Scope::Shared("desk".into()), Access::Write).is_err());
        assert_eq!(m.check("g", &Scope::Own, Access::Write).unwrap(), "group:g");
    }

    #[test]
    fn recall_finds_by_words_and_only_what_was_known() {
        let m = Memory::in_memory(Rules::default()).unwrap();
        let s = "group:g";
        m.remember(
            s,
            &NewFact::new("NVDA", "note", json!(1), "triple top breakout on NVDA"),
            "p",
            10,
        )
        .unwrap();
        m.remember(
            s,
            &NewFact::new("SPY", "note", json!(2), "SPY below its bearish resistance line"),
            "p",
            20,
        )
        .unwrap();
        let hits = m.recall(s, "a breakout above a triple top", AsOf::at(30), 1).unwrap();
        assert_eq!(hits[0].0.subject, "NVDA");
        assert!(
            m.recall(s, "bearish resistance", AsOf::at(15), 5)
                .unwrap()
                .iter()
                .all(|(f, _)| f.subject != "SPY")
        );
    }
}
