//! The exchange calendar: which days trade and their hours, and the sessions of a day.
//!
//! Rows come from `meta/calendar.parquet` (`date, open, close, session_open,
//! session_close`, New York wall times); [`Calendar`] answers from them in memory.

use std::collections::BTreeMap;

use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};

use crate::time::{Ts, ny_at, ny_date};

/// One trading day: the regular session and the extended one around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Day {
    pub date: Date,
    pub open: Time,
    pub close: Time,
    pub session_open: Time,
    pub session_close: Time,
}

/// Where a moment falls in a trading day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Session {
    Pre,
    Rth,
    Post,
}

impl Session {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pre => "pre",
            Self::Rth => "rth",
            Self::Post => "post",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pre" => Some(Self::Pre),
            "rth" => Some(Self::Rth),
            "post" => Some(Self::Post),
            _ => None,
        }
    }
}

/// Trading days by date.
#[derive(Debug, Clone, Default)]
pub struct Calendar {
    days: BTreeMap<Date, Day>,
}

fn hm(t: Time) -> (i8, i8) {
    (t.hour(), t.minute())
}

impl Day {
    /// The four borders of the day as epoch seconds.
    pub fn times(&self) -> [Ts; 4] {
        let at = |t: Time| {
            let (h, m) = hm(t);
            ny_at(self.date, h, m)
        };
        [at(self.session_open), at(self.open), at(self.close), at(self.session_close)]
    }

    /// The session of a moment on this day, `None` outside the extended hours.
    pub fn session_at(&self, t: Ts) -> Option<Session> {
        let [so, o, c, sc] = self.times();
        if t < so || t >= sc {
            None
        } else if t < o {
            Some(Session::Pre)
        } else if t < c {
            Some(Session::Rth)
        } else {
            Some(Session::Post)
        }
    }

    /// Whether the regular session closes before 16:00.
    pub fn early_close(&self) -> bool {
        self.close < Time::constant(16, 0, 0, 0)
    }
}

impl Calendar {
    pub fn new(days: impl IntoIterator<Item = Day>) -> Self {
        Self { days: days.into_iter().map(|d| (d.date, d)).collect() }
    }

    /// From `(date, open, close, session_open, session_close)` strings; bad rows are skipped.
    pub fn from_rows<'a>(rows: impl IntoIterator<Item = [&'a str; 5]>) -> Self {
        let t = |s: &str| s.parse::<Time>().ok();
        Self::new(rows.into_iter().filter_map(|[d, o, c, so, sc]| {
            Some(Day {
                date: d.parse().ok()?,
                open: t(o)?,
                close: t(c)?,
                session_open: t(so).unwrap_or(Time::constant(4, 0, 0, 0)),
                session_close: t(sc).unwrap_or(Time::constant(20, 0, 0, 0)),
            })
        }))
    }

    pub fn day(&self, d: Date) -> Option<&Day> {
        self.days.get(&d)
    }

    /// The session of a moment, `None` on closed days and outside the extended hours.
    pub fn session_at(&self, t: Ts) -> Option<Session> {
        self.day(ny_date(t))?.session_at(t)
    }

    /// Trading days from `start` to `end`, both included.
    pub fn range(&self, start: Date, end: Date) -> impl Iterator<Item = &Day> {
        self.days.range(start..=end).map(|(_, d)| d)
    }

    /// The trading day after `d`.
    pub fn next_day(&self, d: Date) -> Option<&Day> {
        self.days.range(d.tomorrow().ok()?..).next().map(|(_, d)| d)
    }

    pub fn len(&self) -> usize {
        self.days.len()
    }

    pub fn is_empty(&self) -> bool {
        self.days.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Day> {
        self.days.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::parse_ny_minute;
    use jiff::civil::date;

    fn cal() -> Calendar {
        Calendar::from_rows([
            ["2025-11-26", "09:30", "16:00", "04:00", "20:00"],
            ["2025-11-28", "09:30", "13:00", "04:00", "17:00"],
        ])
    }

    #[test]
    fn sessions_of_a_day() {
        let c = cal();
        let at = |s| c.session_at(parse_ny_minute(s).unwrap());
        assert_eq!(at("2025-11-26 04:00"), Some(Session::Pre));
        assert_eq!(at("2025-11-26 09:30"), Some(Session::Rth));
        assert_eq!(at("2025-11-26 16:00"), Some(Session::Post));
        assert_eq!(at("2025-11-26 20:00"), None);
        assert_eq!(at("2025-11-27 10:00"), None); // Thanksgiving
        assert_eq!(at("2025-11-28 13:00"), Some(Session::Post));
        assert!(c.day(date(2025, 11, 28)).unwrap().early_close());
        assert_eq!(c.next_day(date(2025, 11, 26)).unwrap().date, date(2025, 11, 28));
    }
}
