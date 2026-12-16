//! Keeps `data/news_index.db` up to date: stored news files that changed since the last sync are added (items and
//! symbols; the word search is Edge's BM25 since QE16), and the newest items without a vector get one (BGE-small,
//! normalised, stored as float16). The text is untrusted data.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::{Embed, SearchError, clean::safe_url};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS items (id INTEGER PRIMARY KEY, available_at INTEGER NOT NULL, created_at INTEGER NOT NULL, symbols TEXT NOT NULL, source TEXT, headline TEXT NOT NULL, summary TEXT);
CREATE INDEX IF NOT EXISTS items_time ON items(available_at);
CREATE TABLE IF NOT EXISTS item_symbols (symbol TEXT, available_at INTEGER, id INTEGER, PRIMARY KEY (symbol, available_at, id)) WITHOUT ROWID;
DROP TABLE IF EXISTS fts;
CREATE TABLE IF NOT EXISTS emb (id INTEGER PRIMARY KEY, vec BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v TEXT);";

#[derive(Debug)]
pub struct Writer {
    db: Connection,
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else if p.extension().is_some_and(|x| x == "parquet") {
            out.push(p);
        }
    }
}

impl Writer {
    pub fn open(data: &Path) -> Result<Self, SearchError> {
        let db = Connection::open(data.join("news_index.db"))?;
        db.busy_timeout(std::time::Duration::from_secs(30))?;
        db.execute_batch(SCHEMA)?;
        let has_url = db
            .prepare("PRAGMA table_info(items)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .flatten()
            .any(|c| c == "url");
        if !has_url {
            // The article's link came later: every stored file is read again on the next
            // sync, which fills the links of the rows already here.
            db.execute_batch(
                "ALTER TABLE items ADD COLUMN url TEXT; DELETE FROM meta WHERE k LIKE 'file:%';",
            )?;
        }
        Ok(Self { db })
    }

    /// Adds the stored news files that changed since the last sync.
    pub fn sync(&self, news_root: &Path) -> Result<Value, SearchError> {
        let mut all = Vec::new();
        files(news_root, &mut all);
        all.sort();
        let (mut added, mut nfiles) = (0usize, 0usize);
        for f in all {
            let rel = f.strip_prefix(news_root).unwrap_or(&f).display().to_string();
            let key = format!("file:{rel}");
            let mtime = std::fs::metadata(&f)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos())
                .to_string();
            let seen: Option<String> = self
                .db
                .query_row("SELECT v FROM meta WHERE k = ?1", params![key], |r| r.get(0))
                .ok();
            if seen.as_deref() == Some(mtime.as_str()) {
                continue;
            }
            let cols = [
                "id",
                "available_at",
                "created_at",
                "symbols",
                "source",
                "headline",
                "summary",
                "url",
            ];
            let t = norsty_data::pq::read(&f, Some(&cols), &[])
                .map_err(|e| SearchError::Index(e.to_string()))?;
            let (id, a, c) = (t.i64s("id"), t.i64s("available_at"), t.i64s("created_at"));
            let txt = |n: &str| {
                t.strs(n).into_iter().map(Option::unwrap_or_default).collect::<Vec<String>>()
            };
            let (src, head, summ, url) =
                (txt("source"), txt("headline"), txt("summary"), txt("url"));
            let syms: Vec<String> = match t.col("symbols") {
                Some(norsty_data::pq::Col::List(v)) => {
                    v.iter().map(|x| x.as_ref().map(|l| l.join(" ")).unwrap_or_default()).collect()
                }
                _ => vec![String::new(); t.len()],
            };
            let rows: Vec<(i64, i64, i64, String, String, String, String, String)> = (0..t.len())
                .filter_map(|i| {
                    Some((
                        id[i]?,
                        a[i]?,
                        c[i]?,
                        syms[i].clone(),
                        src[i].clone(),
                        head[i].clone(),
                        summ[i].clone(),
                        url[i].clone(),
                    ))
                })
                .collect();
            let tx = self.db.unchecked_transaction()?;
            for (id, avail, created, syms, source, headline, summary, url) in rows {
                let url = safe_url(&url);
                let syms: Vec<&str> = syms.split_whitespace().collect();
                let n = tx.execute(
                    "INSERT OR IGNORE INTO items (id, available_at, created_at, symbols, source, headline, summary, url) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                    params![id, avail, created, format!(" {} ", syms.join(" ")), source, headline, summary, (!url.is_empty()).then_some(url.as_str())],
                )?;
                if n == 0 && !url.is_empty() {
                    tx.execute(
                        "UPDATE items SET url = ?1 WHERE id = ?2 AND url IS NULL",
                        params![url, id],
                    )?;
                }
                if n > 0 {
                    added += 1;
                    for s in &syms {
                        tx.execute(
                            "INSERT OR IGNORE INTO item_symbols VALUES (?1,?2,?3)",
                            params![s, avail, id],
                        )?;
                    }
                }
            }
            tx.execute("INSERT OR REPLACE INTO meta VALUES (?1, ?2)", params![key, mtime])?;
            tx.commit()?;
            nfiles += 1;
        }
        Ok(json!({"files": nfiles, "added": added}))
    }

    /// Embeds the headline and the start of the summary of items without a vector, newest
    /// first (of `symbols` when given, available since `since`).
    pub fn embed(
        &self,
        embedder: &dyn Embed,
        symbols: &[String],
        since: i64,
        limit: usize,
    ) -> Result<usize, SearchError> {
        let mut sql = "SELECT i.id, i.headline, i.summary FROM items i LEFT JOIN emb e ON e.id = i.id WHERE e.id IS NULL AND i.available_at >= ?1".to_string();
        if !symbols.is_empty() {
            let list = symbols
                .iter()
                .map(|s| format!("'{}'", s.replace('\'', "''")))
                .collect::<Vec<_>>()
                .join(",");
            sql += &format!(" AND i.id IN (SELECT id FROM item_symbols WHERE symbol IN ({list}))");
        }
        sql += " ORDER BY i.available_at DESC LIMIT ?2";
        let rows: Vec<(i64, String, Option<String>)> = self
            .db
            .prepare(&sql)?
            .query_map(params![since, limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .flatten()
            .collect();
        let mut done = 0;
        // Small batches: 2048 texts at once grew the ONNX tensors to 19 GB on a 24 GB Mac.
        for chunk in rows.chunks(64) {
            let texts: Vec<String> = chunk
                .iter()
                .map(|(_, h, s)| {
                    format!(
                        "{h}. {}",
                        s.as_deref().unwrap_or("").chars().take(300).collect::<String>()
                    )
                })
                .collect();
            let vecs = embedder.embed(&texts)?;
            let tx = self.db.unchecked_transaction()?;
            for ((id, _, _), v) in chunk.iter().zip(vecs) {
                let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
                let blob: Vec<u8> =
                    v.iter().flat_map(|x| half::f16::from_f32(x / n).to_le_bytes()).collect();
                tx.execute("INSERT OR REPLACE INTO emb VALUES (?1, ?2)", params![id, blob])?;
            }
            tx.commit()?;
            done += chunk.len();
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use norsty_data::pq::{Col, Frame, WriteOpts};

    fn news_file(path: &Path, items: &[(i64, &str, &str, &str)]) {
        let headlines = Col::Str(items.iter().map(|i| Some(i.2.to_owned())).collect());
        let urls = Col::Str(items.iter().map(|i| Some(i.3.to_owned())).collect());
        let frame = Frame::new()
            .with("id", Col::I64(items.iter().map(|i| Some(i.0)).collect()))
            .with(
                "available_at",
                Col::I64(items.iter().map(|i| Some(1_700_000_000 + i.0)).collect()),
            )
            .with("created_at", Col::I64(items.iter().map(|i| Some(1_700_000_000 + i.0)).collect()))
            .with("symbols", Col::List(items.iter().map(|i| Some(vec![i.1.to_owned()])).collect()))
            .with("source", Col::Str(vec![Some("wire".to_owned()); items.len()]))
            .with("headline", headlines)
            .with("summary", Col::Str(vec![Some("more words".to_owned()); items.len()]))
            .with("url", urls);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        norsty_data::pq::write(path, &frame, WriteOpts::default()).unwrap();
    }

    /// A sync adds the new files' items once, keeps only safe links, and embeds them as unit
    /// vectors, a symbol at a time when asked.
    #[test]
    fn sync_adds_once_and_embed_fills_vectors() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("news");
        news_file(
            &root.join("AAPL/2024-01.parquet"),
            &[
                (1, "AAPL", "Apple ships", "https://example.com/a"),
                (2, "AAPL", "Apple again", "javascript:alert(1)"),
            ],
        );
        news_file(&root.join("MSFT/2024-01.parquet"), &[(3, "MSFT", "Microsoft news", "")]);
        let writer = Writer::open(dir.path()).unwrap();
        assert_eq!(writer.sync(&root).unwrap(), json!({"files": 2, "added": 3}));
        assert_eq!(writer.sync(&root).unwrap(), json!({"files": 0, "added": 0}), "a second sync");
        let url = |id: i64| -> Option<String> {
            writer
                .db
                .query_row("SELECT url FROM items WHERE id = ?1", params![id], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(url(1).as_deref(), Some("https://example.com/a"));
        assert_eq!(url(2), None, "an unsafe link is dropped");
        let embedder = crate::HashedWords;
        assert_eq!(writer.embed(&embedder, &["MSFT".to_owned()], 0, 10).unwrap(), 1);
        assert_eq!(writer.embed(&embedder, &[], 0, 10).unwrap(), 2);
        assert_eq!(writer.embed(&embedder, &[], 0, 10).unwrap(), 0, "embedded twice");
        let blob: Vec<u8> =
            writer.db.query_row("SELECT vec FROM emb WHERE id = 1", [], |r| r.get(0)).unwrap();
        let norm: f32 = blob
            .chunks(2)
            .map(|b| half::f16::from_le_bytes([b[0], b[1]]).to_f32().powi(2))
            .sum::<f32>()
            .sqrt();
        assert!((norm - 1.0).abs() < 1e-2, "{norm}");
    }
}
