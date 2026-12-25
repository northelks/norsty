//! Bars of one frame from another: minutes into 5m to 4h, days into weeks.

use norsty_market::sessions::Day;
use norsty_market::time::ny_at;

use crate::data::models::{Bar, Tf};

/// The bars with their New York day.
fn with_days<'a>(bars: impl IntoIterator<Item = &'a Bar>) -> impl Iterator<Item = (Day, &'a Bar)> {
    let mut day: Option<Day> = None;
    bars.into_iter().map(move |b| {
        let now = day.map_or_else(|| Day::of(b.t), |day| day.at(b.t));
        day = Some(now);
        (now, b)
    })
}

/// Adds `b` to the bar that starts at `t`, or starts it.
fn add(out: &mut Vec<Bar>, t: i64, b: &Bar) {
    match out.last_mut() {
        Some(x) if x.t == t => {
            x.h = x.h.max(b.h);
            x.l = x.l.min(b.l);
            x.c = b.c;
            x.v += b.v;
        }
        Some(_) | None => out.push(Bar { t, ..*b }),
    }
}

/// The bars of the regular session.
pub fn regular(minutes: &[Bar]) -> Vec<Bar> {
    with_days(minutes).filter(|(day, b)| day.regular(b.t)).map(|(_, b)| *b).collect()
}

/// Bars of `tf` from minute bars (the regular session only unless `ext`).
pub fn aggregate(minutes: &[Bar], tf: Tf, ext: bool) -> Vec<Bar> {
    let step = tf.minutes() * 60;
    let mut out = Vec::new();
    for (day, b) in with_days(minutes).filter(|(day, b)| ext || day.regular(b.t)) {
        // Buckets anchored at 09:30 so hourly bars start on the half hour like the tape.
        add(&mut out, day.open + (b.t - day.open).div_euclid(step) * step, b);
    }
    out
}

/// Daily bars with the days that only the minutes know yet, today's forming one too.
pub fn with_today(daily: &[Bar], minutes: &[Bar]) -> Vec<Bar> {
    let mut out = daily.to_vec();
    let known = daily.last().map_or(i64::MIN, |b| Day::of(b.t).end);
    for (day, b) in with_days(minutes).filter(|(day, b)| b.t >= known && day.regular(b.t)) {
        add(&mut out, day.open, b);
    }
    out
}

/// Weekly bars from daily ones (weeks start on Monday).
pub fn weekly(daily: &[Bar]) -> Vec<Bar> {
    let mut out = Vec::new();
    for (day, b) in with_days(daily) {
        let past = i64::from(day.date.weekday().to_monday_zero_offset());
        let monday = day.date.saturating_sub(jiff::Span::new().days(past));
        add(&mut out, ny_at(monday, 9, 30), b);
    }
    out
}
