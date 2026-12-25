//! The news of the stocks the user asked about (`news.db`, SQLite), kept by symbol. The text
//! is untrusted: it is cleaned before it is stored, and it is data, never an instruction.
//!
//! An item's time is when its stored text existed; a reader of the past must not see it
//! before that.

use std::{collections::BTreeSet, path::Path};

use norsty_alpaca::download::NewsRow;
use norsty_market::time::{Ts, zoned};
use parking_lot::Mutex;
use rusqlite::{Connection, OpenFlags, params};

use crate::clean::{clean_text, safe_url};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS news (
    symbol TEXT NOT NULL, id INTEGER NOT NULL, time INTEGER NOT NULL,
    headline TEXT NOT NULL, summary TEXT NOT NULL, author TEXT NOT NULL, source TEXT NOT NULL,
    url TEXT NOT NULL, symbols TEXT NOT NULL,
    PRIMARY KEY (symbol, id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS news_time ON news (symbol, time);
CREATE TABLE IF NOT EXISTS asked (symbol TEXT PRIMARY KEY, at INTEGER NOT NULL) WITHOUT ROWID;";

/// The stored news of one symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub symbol: String,
    /// `YYYY-MM`, oldest first.
    pub months: Vec<String>,
    pub items: u64,
    pub bytes: u64,
}

type Result<T> = rusqlite::Result<T>;

#[derive(Debug)]
pub struct News {
    db: Mutex<Connection>,
}

impl News {
    /// The news under the data root, made when missing.
    pub fn open(root: &Path) -> Result<Self> {
        let db = Connection::open(root.join("news.db"))?;
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        db.execute_batch(SCHEMA)?;
        Ok(Self { db: Mutex::new(db) })
    }

    /// The news read only; an error when nothing was downloaded yet.
    pub fn open_stored(root: &Path) -> Result<Self> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY;
        Ok(Self { db: Mutex::new(Connection::open_with_flags(root.join("news.db"), flags)?) })
    }

    /// Stores what was downloaded for `symbol` at `now`; an item stored before is replaced.
    pub fn add(&self, symbol: &str, rows: &[NewsRow], now: Ts) -> Result<()> {
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        for row in rows {
            let headline = clean_text(&row.headline, 240);
            if headline.is_empty() {
                continue;
            }
            let symbols: Vec<String> =
                row.symbols.iter().filter_map(|s| norsty_market::ticker(s)).take(20).collect();
            tx.execute(
                "INSERT OR REPLACE INTO news VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    symbol,
                    row.id,
                    row.time,
                    headline,
                    clean_text(&row.summary, 600),
                    clean_text(&row.author, 80),
                    clean_text(&row.source, 40),
                    safe_url(&row.url),
                    symbols.join(" ")
                ],
            )?;
        }
        tx.execute("INSERT OR REPLACE INTO asked VALUES (?1, ?2)", params![symbol, now])?;
        tx.commit()
    }

    /// When the news of `symbol` were last downloaded.
    pub fn asked(&self, symbol: &str) -> Result<Option<Ts>> {
        let db = self.db.lock();
        db.query_one("SELECT max(at) FROM asked WHERE symbol = ?1", [symbol], |r| r.get(0))
    }

    /// The newest items of `symbol`, newest first.
    pub fn latest(&self, symbol: &str, limit: usize) -> Result<Vec<NewsRow>> {
        let db = self.db.lock();
        let mut query = db.prepare(
            "SELECT id, time, headline, summary, author, source, url, symbols FROM news
             WHERE symbol = ?1 ORDER BY time DESC, id DESC LIMIT ?2",
        )?;
        let rows = query.query_map(params![symbol, limit as i64], |r| {
            Ok(NewsRow {
                id: r.get(0)?,
                time: r.get(1)?,
                headline: r.get(2)?,
                summary: r.get(3)?,
                author: r.get(4)?,
                source: r.get(5)?,
                url: r.get(6)?,
                symbols: r.get::<_, String>(7)?.split(' ').map(str::to_owned).collect(),
            })
        })?;
        rows.collect()
    }

    /// The headlines of `symbol` from `since` to `until`, newest first.
    pub fn headlines(
        &self,
        symbol: &str,
        since: Ts,
        until: Ts,
        limit: usize,
    ) -> Result<Vec<String>> {
        let db = self.db.lock();
        let mut query = db.prepare(
            "SELECT headline FROM news WHERE symbol = ?1 AND time BETWEEN ?2 AND ?3
             ORDER BY time DESC, id DESC LIMIT ?4",
        )?;
        let rows = query.query_map(params![symbol, since, until, limit as i64], |r| r.get(0))?;
        rows.collect()
    }

    /// The symbols the user asked about (or the one given) and what is stored of each.
    pub fn stored(&self, only: Option<&str>) -> Result<Vec<Stored>> {
        let db = self.db.lock();
        let mut asked = db.prepare("SELECT symbol FROM asked WHERE ?1 IS NULL OR symbol = ?1")?;
        let symbols: Vec<String> = asked.query_map([only], |r| r.get(0))?.collect::<Result<_>>()?;
        let mut query = db.prepare(
            "SELECT time, length(headline) + length(summary) + length(url) FROM news
             WHERE symbol = ?1",
        )?;
        let mut out = Vec::new();
        for symbol in symbols {
            let rows: Vec<(Ts, i64)> = query
                .query_map([&symbol], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_>>()?;
            let months: BTreeSet<String> =
                rows.iter().map(|(t, _)| zoned(*t).strftime("%Y-%m").to_string()).collect();
            out.push(Stored {
                symbol,
                months: months.into_iter().collect(),
                items: rows.len() as u64,
                bytes: rows.iter().map(|(_, bytes)| bytes.unsigned_abs()).sum(),
            });
        }
        Ok(out)
    }

    /// Removes the items of `symbol` in `[from, to)`; how many there were.
    pub fn remove(&self, symbol: &str, from: Ts, to: Ts) -> Result<usize> {
        let db = self.db.lock();
        let removed = db.execute(
            "DELETE FROM news WHERE symbol = ?1 AND time >= ?2 AND time < ?3",
            params![symbol, from, to],
        )?;
        db.execute(
            "DELETE FROM asked WHERE symbol = ?1
             AND NOT EXISTS (SELECT 1 FROM news WHERE news.symbol = ?1)",
            [symbol],
        )?;
        Ok(removed)
    }
}
