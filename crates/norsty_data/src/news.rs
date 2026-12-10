//! The news archive (`<root>/news/year=YYYY/month=MM.parquet`, written by the ingest) read
//! item by item: what the SQL over `read_parquet('news/**/*.parquet')` did before D1.

use std::path::Path;

use crate::pq::{self, Col};

/// One stored news item (the columns asked for; the others are `None`).
#[derive(Debug, Clone, Copy)]
pub struct Item<'a> {
    pub id: Option<i64>,
    pub created_at: Option<i64>,
    pub available_at: Option<i64>,
    pub headline: Option<&'a str>,
    pub source: Option<&'a str>,
    /// The tickers it is tagged with (always read).
    pub symbols: &'a [String],
}

/// The year of a news file from its `year=YYYY` folder.
fn year_of(p: &Path) -> Option<i16> {
    p.parent()?.file_name()?.to_str()?.strip_prefix("year=")?.parse().ok()
}

/// Calls `each` for every item of the files of `years` (both included; all when `None`),
/// in file order. `cols` picks among `id`, `created_at`, `available_at`, `headline`,
/// `source`. Unreadable files are skipped with a warning in the log.
pub fn scan(
    root: &Path,
    years: Option<(i16, i16)>,
    cols: &[&str],
    mut each: impl FnMut(&Item<'_>),
) {
    let mut want = vec!["symbols"];
    want.extend(cols.iter().copied());
    for p in pq::files_under(&root.join("news")) {
        if let (Some((a, b)), Some(y)) = (years, year_of(&p))
            && (y < a || y > b)
        {
            continue;
        }
        let scanned = pq::scan(&p, Some(&want), &[], |f| {
            let Some(Col::List(syms)) = f.col("symbols") else { return Ok(()) };
            let opt_i = |name: &str| cols.contains(&name).then(|| f.i64s(name));
            let opt_s = |name: &str| cols.contains(&name).then(|| f.strs(name));
            let (id, c, a) = (opt_i("id"), opt_i("created_at"), opt_i("available_at"));
            let (h, s) = (opt_s("headline"), opt_s("source"));
            let empty: Vec<String> = Vec::new();
            for i in 0..f.len() {
                each(&Item {
                    id: id.as_ref().and_then(|v| v[i]),
                    created_at: c.as_ref().and_then(|v| v[i]),
                    available_at: a.as_ref().and_then(|v| v[i]),
                    headline: h.as_ref().and_then(|v| v[i].as_deref()),
                    source: s.as_ref().and_then(|v| v[i].as_deref()),
                    symbols: syms[i].as_deref().unwrap_or(&empty),
                });
            }
            Ok(())
        });
        if let Err(e) = scanned {
            tracing::warn!(target: "norsty::data", "news: {} skipped: {e}", p.display());
        }
    }
}
