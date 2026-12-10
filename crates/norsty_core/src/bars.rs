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

    /// The first `n` bars (what was known at bar `n - 1`).
    /// The bars already closed at `now` (epoch seconds) for timeframe `tf`: an intraday bar
    /// at its start plus its length, a daily bar at 16:00 New York of its day, a weekly one
    /// at 16:00 on the Friday of its week. The time machine shows only these.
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

    pub fn prefix(&self, n: usize) -> Self {
        let n = n.min(self.len());
        Self {
            t: self.t[..n].to_vec(),
            o: self.o[..n].to_vec(),
            h: self.h[..n].to_vec(),
            l: self.l[..n].to_vec(),
            c: self.c[..n].to_vec(),
            v: self.v[..n].to_vec(),
            s: self.s.get(..n).map(<[String]>::to_vec).unwrap_or_default(),
        }
    }

    /// The last `n` bars.
    pub fn tail(&self, n: usize) -> Self {
        let k = self.len().saturating_sub(n);
        Self {
            t: self.t[k..].to_vec(),
            o: self.o[k..].to_vec(),
            h: self.h[k..].to_vec(),
            l: self.l[k..].to_vec(),
            c: self.c[k..].to_vec(),
            v: self.v[k..].to_vec(),
            s: self.s.get(k..).map(<[String]>::to_vec).unwrap_or_default(),
        }
    }

    /// Bars with `t` in `[start, end)`.
    pub fn between(&self, start: Option<Ts>, end: Option<Ts>) -> Self {
        let lo = start.map_or(0, |s| self.t.partition_point(|&t| t < s));
        let hi = end.map_or(self.len(), |e| self.t.partition_point(|&t| t < e));
        let hi = hi.max(lo);
        Self {
            t: self.t[lo..hi].to_vec(),
            o: self.o[lo..hi].to_vec(),
            h: self.h[lo..hi].to_vec(),
            l: self.l[lo..hi].to_vec(),
            c: self.c[lo..hi].to_vec(),
            v: self.v[lo..hi].to_vec(),
            s: self.s.get(lo..hi).map(<[String]>::to_vec).unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices() {
        let mut b = Bars::default();
        for i in 0..5 {
            let x = f64::from(i);
            b.push(i64::from(i) * 60, x, x, x, x, 1.0);
        }
        assert_eq!(b.prefix(2).c, vec![0.0, 1.0]);
        assert_eq!(b.tail(2).c, vec![3.0, 4.0]);
        assert_eq!(b.between(Some(60), Some(180)).t, vec![60, 120]);
        assert_eq!(tf_minutes("1h"), Some(60));
    }
}
