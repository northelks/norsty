//! The exchange's days by the NYSE's own rules: weekends, the fixed and floating holidays with
//! their observed days, early closes (13:00), and the sessions of a day in New York. One-off
//! closures are only in the downloaded calendar (`norsty_data`).

use jiff::civil::{Date, Weekday, date};

use crate::time::{Ts, ny_at, ny_date, ny_midnight, zoned};

/// The part of the exchange's day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    Closed,
    Pre,
    Regular,
    Post,
}

/// Minutes from New York midnight: the pre-market and the regular open.
pub const PRE: i64 = 4 * 60;
pub const OPEN: i64 = 9 * 60 + 30;
/// After-hours last this long past the regular close.
pub const AFTER_HOURS: i64 = 4 * 60;

/// The regular close of a day, in minutes from midnight.
pub fn close(day: Date) -> i64 {
    if early(day) { 13 * 60 } else { 16 * 60 }
}

/// Minutes since New York midnight, by the clock on the wall.
pub fn minute(t: Ts) -> i64 {
    let time = zoned(t).time();
    i64::from(time.hour()) * 60 + i64::from(time.minute())
}

/// The holiday that closes the exchange on `day`.
pub fn holiday(day: Date) -> Option<&'static str> {
    holidays(day.year()).into_iter().find(|(d, _)| *d == day).map(|(_, name)| name)
}

pub fn is_trading(day: Date) -> bool {
    !matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday) && holiday(day).is_none()
}

/// The session at `t`.
pub fn session(t: Ts) -> Session {
    let day = ny_date(t);
    if !is_trading(day) {
        return Session::Closed;
    }
    let close = close(day);
    match minute(t) {
        m if m < PRE || m >= close + AFTER_HOURS => Session::Closed,
        m if m < OPEN => Session::Pre,
        m if m < close => Session::Regular,
        _ => Session::Post,
    }
}

/// The next regular open after `t`.
pub fn next_open(t: Ts) -> Ts {
    let mut day = ny_date(t);
    loop {
        let open = ny_at(day, 9, 30);
        if open > t && is_trading(day) {
            return open;
        }
        day = day.saturating_add(jiff::Span::new().days(1));
    }
}

/// One New York day as moments, so a walk over bars converts once a day and not once a bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub date: Date,
    /// Midnight, and the next one: 23 to 25 hours apart.
    pub start: Ts,
    pub end: Ts,
    /// The regular session.
    pub open: Ts,
    pub close: Ts,
}

impl Day {
    /// The day that holds `t`.
    pub fn of(t: Ts) -> Self {
        let date = ny_date(t);
        let hour = if early(date) { 13 } else { 16 };
        Self {
            date,
            start: ny_midnight(date),
            end: ny_midnight(date.saturating_add(jiff::Span::new().days(1))),
            open: ny_at(date, 9, 30),
            close: ny_at(date, hour, 0),
        }
    }

    /// This day when it holds `t`, else the one that does.
    #[must_use]
    pub fn at(self, t: Ts) -> Self {
        if (self.start..self.end).contains(&t) { self } else { Self::of(t) }
    }

    pub fn regular(&self, t: Ts) -> bool {
        (self.open..self.close).contains(&t)
    }
}

/// Easter Sunday (the anonymous Gregorian algorithm).
fn easter(y: i16) -> Date {
    let y = i32::from(y);
    let (a, b, c) = (y % 19, y / 100, y % 100);
    let (d, e) = (b / 4, b % 4);
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let (i, k) = (c / 4, c % 4);
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    date(y as i16, month as i8, day as i8)
}

/// The `n`th `wd` of a month (`n` = -1: the last).
pub fn nth(y: i16, m: i8, wd: Weekday, n: i8) -> Date {
    if n > 0 {
        let first = date(y, m, 1);
        let off = (wd.to_monday_zero_offset() - first.weekday().to_monday_zero_offset() + 7) % 7;
        first.saturating_add(jiff::Span::new().days(i64::from(off) + 7 * i64::from(n - 1)))
    } else {
        let last = date(y, m, 1).last_of_month();
        let off = (last.weekday().to_monday_zero_offset() - wd.to_monday_zero_offset() + 7) % 7;
        last.saturating_sub(jiff::Span::new().days(i64::from(off)))
    }
}

/// A holiday on a weekend is kept on the Friday before or the Monday after.
fn observed(d: Date) -> Date {
    match d.weekday() {
        Weekday::Saturday => d.yesterday().unwrap_or(d),
        Weekday::Sunday => d.tomorrow().unwrap_or(d),
        Weekday::Monday
        | Weekday::Tuesday
        | Weekday::Wednesday
        | Weekday::Thursday
        | Weekday::Friday => d,
    }
}

/// The NYSE holidays of a year with their names.
pub fn holidays(y: i16) -> Vec<(Date, &'static str)> {
    let mut h = vec![
        (nth(y, 1, Weekday::Monday, 3), "Martin Luther King Jr. Day"),
        (nth(y, 2, Weekday::Monday, 3), "Washington's Birthday"),
        (easter(y).saturating_sub(jiff::Span::new().days(2)), "Good Friday"),
        (nth(y, 5, Weekday::Monday, -1), "Memorial Day"),
        (observed(date(y, 7, 4)), "Independence Day"),
        (nth(y, 9, Weekday::Monday, 1), "Labor Day"),
        (nth(y, 11, Weekday::Thursday, 4), "Thanksgiving Day"),
        (observed(date(y, 12, 25)), "Christmas Day"),
    ];
    // New Year's Day on a Saturday is not moved to the Friday before (that is another year).
    let ny = date(y, 1, 1);
    if ny.weekday() != Weekday::Saturday {
        h.push((observed(ny), "New Year's Day"));
    }
    if y >= 2022 {
        h.push((observed(date(y, 6, 19)), "Juneteenth"));
    }
    h
}

/// Early closes (13:00): the day after Thanksgiving, Christmas Eve and July 3 on weekdays.
pub fn early(d: Date) -> bool {
    let y = d.year();
    let wd = d.weekday();
    let weekday = !matches!(wd, Weekday::Saturday | Weekday::Sunday);
    (d == nth(y, 11, Weekday::Thursday, 4).tomorrow().unwrap_or(d))
        || (weekday && d == date(y, 12, 24))
        || (weekday && d == date(y, 7, 3) && date(y, 7, 4).weekday() != Weekday::Saturday)
}

/// The exchange days from `start` to `end`.
pub fn days(start: Date, end: Date) -> Vec<Date> {
    let mut out = Vec::new();
    let mut hol = std::collections::BTreeSet::new();
    for y in start.year()..=end.year() {
        hol.extend(holidays(y).into_iter().map(|(day, _)| day));
    }
    let mut d = start;
    while d <= end {
        if !matches!(d.weekday(), Weekday::Saturday | Weekday::Sunday) && !hol.contains(&d) {
            out.push(d);
        }
        let Ok(n) = d.tomorrow() else { break };
        d = n;
    }
    out
}
