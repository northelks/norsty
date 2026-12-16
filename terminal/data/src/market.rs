//! Bars of one frame from another: minutes into 5m to 4h, days into weeks; and a symbol's
//! history as the store gave it.

use crate::cal;
use crate::models::{Bar, Tf};

pub struct History {
    pub daily: Vec<Bar>,
    pub reports: Vec<i64>,
    pub dividends: Vec<(i64, f64)>,
    /// Daily volume baseline (shares).
    pub base_v: f64,
}

/// Bars of `tf` from minute bars (the regular session only unless `ext`).
pub fn aggregate(min: &[Bar], tf: Tf, ext: bool) -> Vec<Bar> {
    let step = tf.minutes() * 60;
    let mut out: Vec<Bar> = Vec::new();
    for b in min {
        let m = cal::ny_minute(b.t);
        let regular = (570..960).contains(&m);
        if !ext && !regular {
            continue;
        }
        // Buckets anchored at 09:30 so hourly bars start on the half hour like the tape.
        let anchor = cal::ny_at(cal::ny_day(b.t), 9, 30);
        let k = (b.t - anchor).div_euclid(step);
        let t = anchor + k * step;
        match out.last_mut() {
            Some(x) if x.t == t => {
                x.h = x.h.max(b.h);
                x.l = x.l.min(b.l);
                x.c = b.c;
                x.v += b.v;
            }
            _ => out.push(Bar { t, ..*b }),
        }
    }
    out
}

/// Weekly bars from daily ones (weeks start on Monday).
pub fn weekly(daily: &[Bar]) -> Vec<Bar> {
    let mut out: Vec<Bar> = Vec::new();
    for b in daily {
        let d = cal::ny_day(b.t);
        let monday = d - i64::from(cal::weekday(d));
        let t = cal::ny_at(monday, 9, 30);
        match out.last_mut() {
            Some(x) if x.t == t => {
                x.h = x.h.max(b.h);
                x.l = x.l.min(b.l);
                x.c = b.c;
                x.v += b.v;
            }
            _ => out.push(Bar { t, ..*b }),
        }
    }
    out
}
