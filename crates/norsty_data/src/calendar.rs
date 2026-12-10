//! The NYSE calendar by the exchange's rules: weekends, the fixed and floating holidays
//! with their observed days, Good Friday, Juneteenth from 2022, early closes (13:00). No
//! one-off closures (they come with the downloaded calendar).

use jiff::civil::{Date, Weekday, date};

/// Easter Sunday (the anonymous Gregorian algorithm).
pub fn easter(y: i16) -> Date {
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
pub fn observed(d: Date) -> Date {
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

/// The NYSE holidays of a year.
pub fn holidays(y: i16) -> Vec<Date> {
    let mut h = vec![
        nth(y, 1, Weekday::Monday, 3),
        nth(y, 2, Weekday::Monday, 3),
        easter(y).saturating_sub(jiff::Span::new().days(2)),
        nth(y, 5, Weekday::Monday, -1),
        observed(date(y, 7, 4)),
        nth(y, 9, Weekday::Monday, 1),
        nth(y, 11, Weekday::Thursday, 4),
        observed(date(y, 12, 25)),
    ];
    // New Year's Day on a Saturday is not moved to the Friday before (that is another year).
    let ny = date(y, 1, 1);
    if ny.weekday() != Weekday::Saturday {
        h.push(observed(ny));
    }
    if y >= 2022 {
        h.push(observed(date(y, 6, 19)));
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
        hol.extend(holidays(y));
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
