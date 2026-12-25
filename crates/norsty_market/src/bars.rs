//! Columnar bars: `t` is the bar open in epoch seconds (UTC); a bar is complete at `t`
//! plus its timeframe (a daily bar at its regular close).

use serde::{Deserialize, Serialize};

use crate::time::Ts;

/// Timeframes by name and minutes, the same set as the API's.
pub const TIMEFRAMES: [(&str, u32); 8] = [
    ("1m", 1),
    ("5m", 5),
    ("15m", 15),
    ("30m", 30),
    ("1h", 60),
    ("4h", 240),
    ("1d", 1440),
    ("1w", 10080),
];

/// Minutes of a timeframe name.
pub fn tf_minutes(tf: &str) -> Option<u32> {
    TIMEFRAMES.iter().find(|(n, _)| *n == tf).map(|(_, m)| *m)
}

/// Columnar OHLCV bars; `s` holds the session of each intraday bar (empty for daily).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Bars {
    pub t: Vec<Ts>,
    pub o: Vec<f64>,
    pub h: Vec<f64>,
    pub l: Vec<f64>,
    pub c: Vec<f64>,
    pub v: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub s: Vec<String>,
}

impl Bars {
    pub fn len(&self) -> usize {
        self.t.len()
    }

    pub fn is_empty(&self) -> bool {
        self.t.is_empty()
    }

    pub fn with_capacity(n: usize) -> Self {
        Self {
            t: Vec::with_capacity(n),
            o: Vec::with_capacity(n),
            h: Vec::with_capacity(n),
            l: Vec::with_capacity(n),
            c: Vec::with_capacity(n),
            v: Vec::with_capacity(n),
            s: Vec::new(),
        }
    }

    pub fn push(&mut self, t: Ts, o: f64, h: f64, l: f64, c: f64, v: f64) {
        self.t.push(t);
        self.o.push(o);
        self.h.push(h);
        self.l.push(l);
        self.c.push(c);
        self.v.push(v);
    }

    /// The bars already closed at `now` (epoch seconds) for timeframe `tf`: an intraday bar
    /// at its start plus its length, a daily bar at 16:00 New York of its day, a weekly one
    /// at 16:00 on the Friday of its week.
    pub fn closed_by(&self, tf: &str, now: Ts) -> Self {
        let mins = i64::from(tf_minutes(tf).unwrap_or(1440));
        let close = |t: Ts| -> Ts {
            if mins < 1440 {
                return t + mins * 60;
            }
            let d = crate::time::ny_date(t);
            let d = if mins > 1440 {
                let back = i64::from(d.weekday().to_monday_zero_offset());
                d.checked_add(jiff::Span::new().days(4 - back)).unwrap_or(d)
            } else {
                d
            };
            crate::time::ny_at(d, 16, 0)
        };
        let n = self.t.partition_point(|&t| close(t) <= now);
        if n == self.len() { self.clone() } else { self.prefix(n) }
    }

    /// The first `n` bars (what was known at bar `n - 1`).
    pub fn prefix(&self, n: usize) -> Self {
        self.slice(0..n.min(self.len()))
    }

    /// The last `n` bars.
    pub fn tail(&self, n: usize) -> Self {
        self.slice(self.len().saturating_sub(n)..self.len())
    }

    fn slice(&self, rows: std::ops::Range<usize>) -> Self {
        Self {
            t: self.t[rows.clone()].to_vec(),
            o: self.o[rows.clone()].to_vec(),
            h: self.h[rows.clone()].to_vec(),
            l: self.l[rows.clone()].to_vec(),
            c: self.c[rows.clone()].to_vec(),
            v: self.v[rows.clone()].to_vec(),
            s: self.s.get(rows).map(<[String]>::to_vec).unwrap_or_default(),
        }
    }
}

/// One bar, as a chart draws it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Bar {
    /// Bar start, epoch seconds.
    pub t: i64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
}

/// A chart's timeframe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tf {
    M1,
    M5,
    M15,
    M30,
    H1,
    H4,
    D1,
    W1,
}

impl Tf {
    pub const ALL: [Self; 8] =
        [Self::M1, Self::M5, Self::M15, Self::M30, Self::H1, Self::H4, Self::D1, Self::W1];

    pub const fn label(self) -> &'static str {
        match self {
            Self::M1 => "1M",
            Self::M5 => "5M",
            Self::M15 => "15M",
            Self::M30 => "30M",
            Self::H1 => "1H",
            Self::H4 => "4H",
            Self::D1 => "1D",
            Self::W1 => "1W",
        }
    }

    /// The name the store, the API and the command line use.
    pub const fn name(self) -> &'static str {
        match self {
            Self::M1 => "1m",
            Self::M5 => "5m",
            Self::M15 => "15m",
            Self::M30 => "30m",
            Self::H1 => "1h",
            Self::H4 => "4h",
            Self::D1 => "1d",
            Self::W1 => "1w",
        }
    }

    pub const fn minutes(self) -> i64 {
        match self {
            Self::M1 => 1,
            Self::M5 => 5,
            Self::M15 => 15,
            Self::M30 => 30,
            Self::H1 => 60,
            Self::H4 => 240,
            Self::D1 => 1440,
            Self::W1 => 7 * 1440,
        }
    }

    pub const fn intraday(self) -> bool {
        self.minutes() < 1440
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.label().eq_ignore_ascii_case(s))
    }
}
