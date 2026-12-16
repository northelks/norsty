//! Theses and their audit (plan R6). A researcher states a thesis on a symbol at a moment
//! (which way the price goes over the next columns); the auditor wakes when it is due, by
//! the runtime's clock (N new columns on the symbol's chart, or K days), measures what
//! happened and keeps a lesson. A thesis made in the held-out period (from 2024) is marked
//! so: its lesson never reaches a writing agent.

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::gates::{HELD_OUT_FROM, day};
use crate::store::{Store, StoreError};

/// Which way a thesis says the price goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    Down,
}

impl Direction {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Up, Self::Down].into_iter().find(|d| d.name() == text)
    }
}

/// Where a thesis stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    Confirmed,
    Invalidated,
}

impl Status {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Confirmed => "confirmed",
            Self::Invalidated => "invalidated",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Pending, Self::Confirmed, Self::Invalidated].into_iter().find(|s| s.name() == text)
    }
}

/// A thesis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thesis {
    pub id: i64,
    pub symbol: String,
    pub direction: Direction,
    pub claim: String,
    /// Due after this many new columns of the symbol's 1% x 3 chart...
    pub columns: u32,
    /// ...or this many days, whichever comes first.
    pub days: u32,
    pub author: String,
    /// When it was made (the runtime's clock, epoch ms) and the close then.
    pub made_ms: i64,
    pub made_close: f64,
    pub status: Status,
    pub audited_ms: Option<i64>,
    /// The move by the audit, in boxes of 1% (positive: up).
    pub moved_boxes: Option<f64>,
    pub lesson: Option<String>,
    /// Made in the held-out period: its lesson stays away from writing agents.
    pub held_out: bool,
    /// The earlier thesis whose lesson this one's repeats in meaning: it strengthens that
    /// lesson instead of standing beside it.
    #[serde(default)]
    pub repeats: Option<i64>,
}

/// A thesis to keep.
#[derive(Debug, Clone, PartialEq)]
pub struct NewThesis {
    pub symbol: String,
    pub direction: Direction,
    pub claim: String,
    pub columns: u32,
    pub days: u32,
    pub author: String,
    pub made_ms: i64,
    pub made_close: f64,
}

/// What an audit found.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Verdict {
    pub status: Status,
    pub moved_boxes: f64,
}

/// The move from `then` to `now` in boxes of `box_pct`, and whether it went the thesis's
/// way by at least a box.
#[must_use]
pub fn verdict(direction: Direction, then: f64, now: f64, box_pct: f64) -> Verdict {
    let boxes = if then > 0.0 && now > 0.0 {
        (now / then).ln() / (1.0 + box_pct / 100.0).ln()
    } else {
        0.0
    };
    let went = match direction {
        Direction::Up => boxes >= 1.0,
        Direction::Down => boxes <= -1.0,
    };
    Verdict {
        status: if went { Status::Confirmed } else { Status::Invalidated },
        moved_boxes: boxes,
    }
}

/// Whether a thesis is due at `now_ms`: `new_columns` columns of its chart started after it
/// was made, or its days have passed.
#[must_use]
pub fn due(thesis: &Thesis, new_columns: usize, now_ms: i64) -> bool {
    new_columns >= thesis.columns as usize
        || now_ms - thesis.made_ms >= i64::from(thesis.days) * 86_400_000
}

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS theses (
    id INTEGER PRIMARY KEY AUTOINCREMENT, symbol TEXT NOT NULL, direction TEXT NOT NULL,
    claim TEXT NOT NULL, columns INTEGER NOT NULL, days INTEGER NOT NULL, author TEXT NOT NULL,
    made_ms INTEGER NOT NULL, made_close REAL NOT NULL, status TEXT NOT NULL,
    audited_ms INTEGER, moved_boxes REAL, lesson TEXT, held_out INTEGER NOT NULL,
    repeats INTEGER);
";

/// Brings a store made before a column was added up to [`SCHEMA`].
pub(crate) fn migrate(db: &rusqlite::Connection) -> rusqlite::Result<()> {
    let has_repeats: bool = db.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('theses') WHERE name = 'repeats'",
        [],
        |r| r.get(0),
    )?;
    if !has_repeats {
        db.execute_batch("ALTER TABLE theses ADD COLUMN repeats INTEGER;")?;
    }
    Ok(())
}

const COLUMNS: &str = "id, symbol, direction, claim, columns, days, author, made_ms, made_close, status, audited_ms, moved_boxes, lesson, held_out, repeats";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Thesis> {
    let direction: String = r.get(2)?;
    let status: String = r.get(9)?;
    Ok(Thesis {
        id: r.get(0)?,
        symbol: r.get(1)?,
        direction: Direction::parse(&direction).unwrap_or(Direction::Up),
        claim: r.get(3)?,
        columns: r.get(4)?,
        days: r.get(5)?,
        author: r.get(6)?,
        made_ms: r.get(7)?,
        made_close: r.get(8)?,
        status: Status::parse(&status).unwrap_or(Status::Pending),
        audited_ms: r.get(10)?,
        moved_boxes: r.get(11)?,
        lesson: r.get(12)?,
        held_out: r.get::<_, i64>(13)? != 0,
        repeats: r.get(14)?,
    })
}

impl Store {
    /// Keeps a thesis; its id.
    pub fn add_thesis(&self, t: &NewThesis) -> Result<i64, StoreError> {
        let held_out = t.made_ms >= day(HELD_OUT_FROM) * 1000;
        self.with_db(|db| {
            db.execute(
                "INSERT INTO theses (symbol, direction, claim, columns, days, author, made_ms, made_close, status, held_out) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', ?9)",
                params![t.symbol, t.direction.name(), t.claim, t.columns, t.days, t.author, t.made_ms, t.made_close, i64::from(held_out)],
            )?;
            Ok(db.last_insert_rowid())
        })
    }

    /// Pending theses made by `now_ms`.
    pub fn pending_theses(&self, now_ms: i64) -> Result<Vec<Thesis>, StoreError> {
        self.with_db(|db| {
            let mut st = db.prepare(&format!("SELECT {COLUMNS} FROM theses WHERE status = 'pending' AND made_ms <= ?1 ORDER BY made_ms"))?;
            st.query_map(params![now_ms], row)?.collect()
        })
    }

    /// Every thesis, newest first.
    pub fn theses(&self) -> Result<Vec<Thesis>, StoreError> {
        self.with_db(|db| {
            let mut st =
                db.prepare(&format!("SELECT {COLUMNS} FROM theses ORDER BY made_ms DESC"))?;
            st.query_map([], row)?.collect()
        })
    }

    pub fn thesis(&self, id: i64) -> Result<Option<Thesis>, StoreError> {
        self.with_db(|db| {
            db.query_row(&format!("SELECT {COLUMNS} FROM theses WHERE id = ?1"), params![id], row)
                .optional()
        })
    }

    /// Closes a thesis with its verdict and lesson; `repeats` names the earlier thesis whose
    /// lesson this one repeats ([`Store::lessons_to_repeat`]).
    pub fn audit_thesis(
        &self,
        id: i64,
        verdict: Verdict,
        lesson: &str,
        repeats: Option<i64>,
        at_ms: i64,
    ) -> Result<(), StoreError> {
        self.with_db(|db| {
            db.execute(
                "UPDATE theses SET status = ?2, moved_boxes = ?3, lesson = ?4, audited_ms = ?5, repeats = ?6 WHERE id = ?1",
                params![id, verdict.status.name(), verdict.moved_boxes, lesson, at_ms, repeats],
            )?;
            Ok(())
        })
    }

    /// The lessons a new lesson of `id` may repeat: those of theses audited by `now_ms` that
    /// repeat none, on the same side of the held-out line as `id` (a held-out lesson never
    /// strengthens one a writer reads, nor hides behind one), with their thesis ids.
    pub fn lessons_to_repeat(
        &self,
        id: i64,
        now_ms: i64,
    ) -> Result<Vec<(i64, String)>, StoreError> {
        self.with_db(|db| {
            let mut st = db.prepare(
                "SELECT id, lesson FROM theses WHERE lesson IS NOT NULL AND repeats IS NULL AND audited_ms <= ?2 AND id != ?1 AND held_out = (SELECT held_out FROM theses WHERE id = ?1) ORDER BY audited_ms DESC",
            )?;
            st.query_map(params![id, now_ms], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
        })
    }

    /// Lessons a writing agent may read: audited by `now_ms`, from theses made before the
    /// held-out period, newest first; a lesson others repeated says how often it was seen.
    pub fn lessons_for_writers(
        &self,
        now_ms: i64,
        limit: usize,
    ) -> Result<Vec<String>, StoreError> {
        self.with_db(|db| {
            let mut st = db.prepare(
                "SELECT t.symbol, t.direction, t.status, t.moved_boxes, t.lesson, (SELECT COUNT(*) FROM theses r WHERE r.repeats = t.id AND r.held_out = 0 AND r.audited_ms <= ?1) FROM theses t WHERE t.held_out = 0 AND t.lesson IS NOT NULL AND t.repeats IS NULL AND t.audited_ms <= ?1 ORDER BY t.audited_ms DESC LIMIT ?2",
            )?;
            st.query_map(params![now_ms, i64::try_from(limit).unwrap_or(i64::MAX)], |r| {
                let (symbol, direction, status, moved, lesson, again): (String, String, String, f64, String, i64) =
                    (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?);
                let seen = if again > 0 { format!(" (seen {} times)", again + 1) } else { String::new() };
                Ok(format!("{symbol} {direction}: {status} ({moved:+.1} boxes). {lesson}{seen}"))
            })?
            .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_verdict_needs_a_box_the_thesis_way() {
        assert_eq!(verdict(Direction::Up, 100.0, 101.5, 1.0).status, Status::Confirmed);
        assert_eq!(verdict(Direction::Up, 100.0, 100.5, 1.0).status, Status::Invalidated);
        assert_eq!(verdict(Direction::Down, 100.0, 98.0, 1.0).status, Status::Confirmed);
        assert!(verdict(Direction::Down, 100.0, 98.0, 1.0).moved_boxes < -1.0);
    }

    #[test]
    fn held_out_lessons_never_reach_writers() {
        let store = Store::in_memory().unwrap();
        let make = |made_ms| NewThesis {
            symbol: "SPY".into(),
            direction: Direction::Up,
            claim: "up".into(),
            columns: 3,
            days: 20,
            author: "researcher".into(),
            made_ms,
            made_close: 100.0,
        };
        let early = store.add_thesis(&make(day((2020, 3, 2)) * 1000)).unwrap();
        let late = store.add_thesis(&make(day((2025, 3, 3)) * 1000)).unwrap();
        let v = verdict(Direction::Up, 100.0, 103.0, 1.0);
        let now = day((2026, 1, 1)) * 1000;
        store.audit_thesis(early, v, "breakouts held in 2020", None, now).unwrap();
        store.audit_thesis(late, v, "breakouts held in 2025", None, now).unwrap();
        let lessons = store.lessons_for_writers(now, 10).unwrap();
        assert_eq!(lessons.len(), 1, "{lessons:?}");
        assert!(lessons[0].contains("2020"));
        assert!(store.thesis(late).unwrap().unwrap().held_out);
        assert!(store.pending_theses(now).unwrap().is_empty());
    }

    #[test]
    fn a_store_made_before_repeats_gains_the_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("programs.db");
        {
            let db = rusqlite::Connection::open(&path).unwrap();
            db.execute_batch(
                "CREATE TABLE theses (
                id INTEGER PRIMARY KEY AUTOINCREMENT, symbol TEXT NOT NULL, direction TEXT NOT NULL,
                claim TEXT NOT NULL, columns INTEGER NOT NULL, days INTEGER NOT NULL, author TEXT NOT NULL,
                made_ms INTEGER NOT NULL, made_close REAL NOT NULL, status TEXT NOT NULL,
                audited_ms INTEGER, moved_boxes REAL, lesson TEXT, held_out INTEGER NOT NULL);
                INSERT INTO theses (symbol, direction, claim, columns, days, author, made_ms, made_close, status, held_out)
                VALUES ('SPY', 'up', 'up', 3, 20, 'researcher', 0, 100.0, 'pending', 0);",
            )
            .unwrap();
        }
        let store = Store::open(&path).unwrap();
        let theses = store.theses().unwrap();
        assert_eq!(theses.len(), 1);
        assert_eq!(theses[0].repeats, None);
        // A second open finds the column there.
        drop(store);
        assert!(Store::open(&path).is_ok());
    }

    #[test]
    fn a_repeated_lesson_strengthens_the_first() {
        let store = Store::in_memory().unwrap();
        let make = |made_ms| NewThesis {
            symbol: "SPY".into(),
            direction: Direction::Up,
            claim: "up".into(),
            columns: 3,
            days: 20,
            author: "researcher".into(),
            made_ms,
            made_close: 100.0,
        };
        let v = verdict(Direction::Up, 100.0, 103.0, 1.0);
        let now = day((2026, 1, 1)) * 1000;
        let first = store.add_thesis(&make(day((2020, 3, 2)) * 1000)).unwrap();
        let second = store.add_thesis(&make(day((2020, 4, 1)) * 1000)).unwrap();
        let held_out = store.add_thesis(&make(day((2025, 3, 3)) * 1000)).unwrap();
        store.audit_thesis(first, v, "one-box breakouts fail", None, now).unwrap();
        assert_eq!(
            store.lessons_to_repeat(second, now).unwrap(),
            vec![(first, "one-box breakouts fail".to_owned())]
        );
        // A held-out thesis may not strengthen a lesson a writer reads.
        assert!(store.lessons_to_repeat(held_out, now).unwrap().is_empty());
        store.audit_thesis(second, v, "one-box breakouts fail again", Some(first), now).unwrap();
        let lessons = store.lessons_for_writers(now, 10).unwrap();
        assert_eq!(lessons.len(), 1, "{lessons:?}");
        assert!(lessons[0].ends_with("one-box breakouts fail (seen 2 times)"), "{lessons:?}");
        // The repeating thesis is itself no candidate.
        let third = store.add_thesis(&make(day((2020, 5, 1)) * 1000)).unwrap();
        assert_eq!(store.lessons_to_repeat(third, now).unwrap().len(), 1);
    }

    #[test]
    fn a_thesis_is_due_by_columns_or_days() {
        let t = Thesis {
            id: 1,
            symbol: "SPY".into(),
            direction: Direction::Up,
            claim: String::new(),
            columns: 3,
            days: 20,
            author: String::new(),
            made_ms: 0,
            made_close: 1.0,
            status: Status::Pending,
            audited_ms: None,
            moved_boxes: None,
            lesson: None,
            held_out: false,
            repeats: None,
        };
        assert!(!due(&t, 2, 86_400_000));
        assert!(due(&t, 3, 86_400_000));
        assert!(due(&t, 0, 20 * 86_400_000));
    }
}
