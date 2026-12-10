//! The gatekeeper (plan R6): whether a program may open a position on a ticker at a moment.
//! By code, no model: blocked around an expected quarterly report and on the user's block
//! list, allowed otherwise. Long only is the DSL's own rule in v0, so no ticker needs it.
//!
//! Alpaca has no earnings calendar, so a report is expected 91 days after the last 10-Q or
//! 10-K known by then (EDGAR's acceptance time, `data/edgar/edgar.db`), and blocked from a
//! week before to two days after. Without filings the reason says reports are unknown.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use serde::Serialize;

const DAY: i64 = 86_400;
/// A quarter between reports.
pub const REPORT_EVERY_DAYS: i64 = 91;
pub const BLOCK_BEFORE_DAYS: i64 = 7;
pub const BLOCK_AFTER_DAYS: i64 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Allowed,
    Blocked,
}

/// The gatekeeper's facts.
#[derive(Debug, Clone, Default)]
pub struct Gatekeeper {
    /// Acceptance times (epoch s) of each symbol's 10-Q and 10-K, oldest first.
    reports: HashMap<String, Vec<i64>>,
    blocked: BTreeSet<String>,
    filings_known: bool,
}

impl Gatekeeper {
    /// From reports and a block list (tests, other stores).
    #[must_use]
    pub fn new(reports: HashMap<String, Vec<i64>>, blocked: BTreeSet<String>) -> Self {
        let mut reports = reports;
        for times in reports.values_mut() {
            times.sort_unstable();
        }
        Self { filings_known: !reports.is_empty(), reports, blocked }
    }

    /// From the data folder: EDGAR's filings when downloaded, the user's block list
    /// (`gatekeeper.json`: `{"blocked": ["SYM"]}`) when written.
    #[must_use]
    pub fn open(data: &Path) -> Self {
        let mut reports: HashMap<String, Vec<i64>> = HashMap::new();
        let db = data.join("edgar").join("edgar.db");
        if db.exists() {
            match Self::read_reports(&db) {
                Ok(r) => reports = r,
                Err(e) => {
                    tracing::warn!(error = %e, "the gatekeeper could not read EDGAR's filings")
                }
            }
        }
        let blocked = std::fs::read(data.join("gatekeeper.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .map(|v| {
                v["blocked"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str().map(str::to_uppercase))
                    .collect()
            })
            .unwrap_or_default();
        Self::new(reports, blocked)
    }

    fn read_reports(db: &Path) -> rusqlite::Result<HashMap<String, Vec<i64>>> {
        let conn =
            rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut st = conn.prepare("SELECT symbol, accepted_at FROM filings WHERE form IN ('10-Q', '10-K') AND accepted_at > 0")?;
        let mut out: HashMap<String, Vec<i64>> = HashMap::new();
        for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (symbol, at) = row?;
            out.entry(symbol).or_default().push(at);
        }
        Ok(out)
    }

    /// May a position open on `symbol` at `at` (epoch s)? With the reason.
    #[must_use]
    pub fn permission(&self, symbol: &str, at: i64) -> (Permission, String) {
        let symbol = symbol.to_uppercase();
        if self.blocked.contains(&symbol) {
            return (Permission::Blocked, "blocked by the user".to_owned());
        }
        let known = self
            .reports
            .get(&symbol)
            .and_then(|times| times.iter().rev().find(|t| **t <= at).copied());
        let Some(last) = known else {
            let why = if self.filings_known {
                "no report of it known by then"
            } else {
                "reports unknown (EDGAR not downloaded)"
            };
            return (Permission::Allowed, why.to_owned());
        };
        let expected = last + REPORT_EVERY_DAYS * DAY;
        if at >= expected - BLOCK_BEFORE_DAYS * DAY && at <= expected + BLOCK_AFTER_DAYS * DAY {
            let days = (expected - at) / DAY;
            let when = match days {
                d if d > 0 => format!("in about {d} days"),
                0 => "about now".to_owned(),
                d => format!("about {} days ago", -d),
            };
            return (
                Permission::Blocked,
                format!("a report is expected {when} (91 days after the last)"),
            );
        }
        (Permission::Allowed, "no report expected within a week".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_around_an_expected_report_and_by_the_user() {
        let last = 1_700_000_000;
        let g = Gatekeeper::new(
            HashMap::from([("AAPL".to_owned(), vec![last - 91 * DAY, last])]),
            BTreeSet::from(["GME".to_owned()]),
        );
        let expected = last + 91 * DAY;
        assert_eq!(g.permission("aapl", expected - 3 * DAY).0, Permission::Blocked);
        assert_eq!(g.permission("AAPL", expected - 30 * DAY).0, Permission::Allowed);
        assert_eq!(g.permission("AAPL", expected + 5 * DAY).0, Permission::Allowed);
        assert_eq!(g.permission("GME", expected).0, Permission::Blocked);
        // A filing not yet accepted at the moment does not count.
        let (p, why) = g.permission("AAPL", last - 3 * DAY);
        assert_eq!(p, Permission::Blocked, "{why}: the report before `last` is expected then");
    }
}
