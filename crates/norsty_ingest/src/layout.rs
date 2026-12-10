//! Where every data set lives under the data root, and the trading calendar.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use jiff::civil::{Date, Time};
use jiff::{Timestamp, ToSpan};

use crate::IngestError;

pub fn d(y: i16, m: i8, day: i8) -> Date {
    Date::new(y, m, day).expect("a valid date")
}

pub fn history_start() -> Date {
    d(2016, 1, 1)
}

pub fn news_start() -> Date {
    d(2015, 1, 1)
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub root: PathBuf,
    /// The bars' tree: `<root>/bars`, or `<root>/bars/feed=iex` for the IEX history.
    pub bars: PathBuf,
}

impl Layout {
    pub fn new(root: &Path) -> Self {
        Self { root: root.to_path_buf(), bars: root.join("bars") }
    }

    /// The same store with its bars from another feed (`iex`): meta, news and the rest
    /// stay shared, the bars sit in `bars/feed=<feed>` in the same layout.
    pub fn with_feed(mut self, feed: &str) -> Self {
        self.bars = self.root.join("bars").join(format!("feed={feed}"));
        self
    }

    pub fn meta(&self) -> PathBuf {
        self.root.join("meta")
    }

    pub fn meta_file(&self, name: &str) -> PathBuf {
        self.meta().join(format!("{name}.parquet"))
    }

    pub fn daily(&self) -> PathBuf {
        self.bars.join("tf=1440").join("daily.parquet")
    }

    pub fn minute(&self, symbol: &str, year: i16) -> PathBuf {
        self.intraday(symbol, year, 1)
    }

    /// Intraday bars of `minutes` (1, 5, 15, 60), one file per symbol and year; only the 1m
    /// tree feeds the backtests, the others are kept for the charts.
    pub fn intraday(&self, symbol: &str, year: i16, minutes: u32) -> PathBuf {
        self.bars
            .join(format!("tf={minutes}"))
            .join(format!("year={year}"))
            .join(format!("{symbol}.parquet"))
    }

    pub fn news(&self, year: i16, month: i8) -> PathBuf {
        self.root
            .join("news")
            .join(format!("year={year}"))
            .join(format!("month={month:02}.parquet"))
    }

    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
}

/// A SQL string literal of a path.
pub fn lit(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "''"))
}

pub fn ny() -> jiff::tz::TimeZone {
    norsty_core::time::ny()
}

/// The New York day of an instant.
pub fn ny_day(t: Timestamp) -> Date {
    t.to_zoned_datetime(ny()).date()
}

pub fn ny_midnight(day: Date) -> Timestamp {
    day.to_zoned_datetime(ny()).map_or(Timestamp::UNIX_EPOCH, |z| z.timestamp())
}

pub fn utc_iso(t: Timestamp) -> String {
    t.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// `end` moved back so a query never asks for the last 15 minutes (the free plan has no
/// SIP data for them).
pub fn sip_end(end: Timestamp) -> Timestamp {
    let cap = Timestamp::now().checked_sub(16.minutes()).unwrap_or(end);
    end.min(cap)
}

/// Trading days with their regular close (New York time).
#[derive(Debug, Clone, Default)]
pub struct Calendar {
    pub days: Vec<Date>,
    close: BTreeMap<Date, Time>,
}

impl Calendar {
    pub fn from_rows(rows: &[(String, String)]) -> Self {
        let mut close = BTreeMap::new();
        for (day, c) in rows {
            if let (Ok(day), Ok(t)) = (day.parse::<Date>(), format!("{c}:00").parse::<Time>()) {
                close.insert(day, t);
            }
        }
        Self { days: close.keys().copied().collect(), close }
    }

    pub fn load(layout: &Layout) -> Result<Self, IngestError> {
        let f =
            norsty_data::pq::read(&layout.meta_file("calendar"), Some(&["date", "close"]), &[])?;
        let rows: Vec<(String, String)> = f
            .strs("date")
            .into_iter()
            .zip(f.strs("close"))
            .filter_map(|(d, c)| Some((d?, c?)))
            .collect();
        Ok(Self::from_rows(&rows))
    }

    /// End of the regular session.
    pub fn close(&self, day: Date) -> Timestamp {
        let t = self.close.get(&day).copied().unwrap_or(Time::constant(16, 0, 0, 0));
        day.to_datetime(t).to_zoned_datetime(ny()).map_or(Timestamp::UNIX_EPOCH, |z| z.timestamp())
    }

    pub fn close_time(&self, day: Date) -> Option<Time> {
        self.close.get(&day).copied()
    }

    /// End of the after-hours session: four hours after the regular close.
    pub fn session_end(&self, day: Date) -> Timestamp {
        self.close(day).checked_add(4.hours()).unwrap_or(Timestamp::MAX)
    }

    /// Trading days in `[a, b]`.
    pub fn between(&self, a: Date, b: Date) -> Vec<Date> {
        self.days.iter().copied().filter(|x| a <= *x && *x <= b).collect()
    }

    /// The latest trading day whose extended session ended `lag` before `now` (the free
    /// plan serves no bars from the latest 15 minutes, hence the lag).
    pub fn last_closed(&self, now: Timestamp) -> Option<Date> {
        let today = ny_day(now);
        self.days.iter().rev().copied().find(|x| {
            *x <= today && self.session_end(*x).checked_add(20.minutes()).is_ok_and(|e| e <= now)
        })
    }
}
