//! Days and sessions: civil dates from day numbers, the NYSE calendar (weekends, the usual
//! holidays with their observed days, early closes) and New York clock times. Winter time
//! all year (UTC−5) like the HUD; good enough for a made-up market.

pub const NY_OFFSET: i64 = -5 * 3600;

/// Days since 1970-01-01 → (year, month, day).
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// (year, month, day) → days since 1970-01-01.
pub fn days_from(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// 0 = Monday … 6 = Sunday.
pub fn weekday(days: i64) -> u32 {
    ((days + 3).rem_euclid(7)) as u32
}

fn nth_weekday(y: i64, m: u32, wd: u32, n: u32) -> i64 {
    let first = days_from(y, m, 1);
    let off = (wd + 7 - weekday(first)) % 7;
    first + i64::from(off) + 7 * (i64::from(n) - 1)
}

fn last_weekday(y: i64, m: u32, wd: u32) -> i64 {
    let next = if m == 12 { days_from(y + 1, 1, 1) } else { days_from(y, m + 1, 1) };
    let last = next - 1;
    last - i64::from((weekday(last) + 7 - wd) % 7)
}

fn observed(d: i64) -> i64 {
    match weekday(d) {
        5 => d - 1,
        6 => d + 1,
        _ => d,
    }
}

/// Easter Sunday (anonymous Gregorian algorithm).
fn easter(y: i64) -> i64 {
    let a = y % 19;
    let b = y / 100;
    let c = y % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    days_from(y, month as u32, day as u32)
}

/// NYSE holidays of a year with their names.
pub fn holidays(y: i64) -> Vec<(i64, &'static str)> {
    let mut v = vec![
        (observed(days_from(y, 1, 1)), "New Year's Day"),
        (nth_weekday(y, 1, 0, 3), "Martin Luther King Jr. Day"),
        (nth_weekday(y, 2, 0, 3), "Washington's Birthday"),
        (easter(y) - 2, "Good Friday"),
        (last_weekday(y, 5, 0), "Memorial Day"),
        (observed(days_from(y, 7, 4)), "Independence Day"),
        (nth_weekday(y, 9, 0, 1), "Labor Day"),
        (nth_weekday(y, 11, 3, 4), "Thanksgiving Day"),
        (observed(days_from(y, 12, 25)), "Christmas Day"),
    ];
    if y >= 2022 {
        v.push((observed(days_from(y, 6, 19)), "Juneteenth"));
    }
    v.sort();
    v
}

pub fn is_holiday(d: i64) -> bool {
    let (y, _, _) = civil(d);
    holidays(y).iter().any(|h| h.0 == d) || holidays(y + 1).iter().any(|h| h.0 == d)
}

pub fn is_trading(d: i64) -> bool {
    weekday(d) < 5 && !is_holiday(d)
}

/// Early closes at 13:00: the day after Thanksgiving, Christmas Eve, 3 July.
pub fn is_early(d: i64) -> bool {
    let (y, m, dd) = civil(d);
    is_trading(d)
        && (d == nth_weekday(y, 11, 3, 4) + 1 || (m == 12 && dd == 24) || (m == 7 && dd == 3))
}

/// The New York day number of an epoch second.
pub fn ny_day(epoch: i64) -> i64 {
    (epoch + NY_OFFSET).div_euclid(86_400)
}

/// Epoch seconds of a New York wall time on a day.
pub fn ny_at(day: i64, h: i64, m: i64) -> i64 {
    day * 86_400 + h * 3600 + m * 60 - NY_OFFSET
}

/// Minutes since New York midnight.
pub fn ny_minute(epoch: i64) -> i64 {
    (epoch + NY_OFFSET).rem_euclid(86_400) / 60
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    Closed,
    Pre,
    Regular,
    Post,
}

impl Session {
    pub fn label(self) -> &'static str {
        match self {
            Session::Closed => "CLOSED",
            Session::Pre => "PRE",
            Session::Regular => "OPEN",
            Session::Post => "POST",
        }
    }
}

pub fn session(epoch: i64) -> Session {
    let d = ny_day(epoch);
    if !is_trading(d) {
        return Session::Closed;
    }
    let m = ny_minute(epoch);
    let close = if is_early(d) { 13 * 60 } else { 16 * 60 };
    if (4 * 60..9 * 60 + 30).contains(&m) {
        Session::Pre
    } else if (9 * 60 + 30..close).contains(&m) {
        Session::Regular
    } else if (close..20 * 60).contains(&m) {
        Session::Post
    } else {
        Session::Closed
    }
}

/// The last session that closed at or before `epoch`.
pub fn last_closed(epoch: i64) -> i64 {
    let mut d = ny_day(epoch);
    if ny_minute(epoch) < 16 * 60 || !is_trading(d) {
        d -= 1;
    }
    while !is_trading(d) {
        d -= 1;
    }
    d
}

pub const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
pub const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub fn fmt_day(d: i64) -> String {
    let (y, m, dd) = civil(d);
    format!("{dd} {} {y}", MONTHS[m as usize - 1])
}

pub fn iso(d: i64) -> String {
    let (y, m, dd) = civil(d);
    format!("{y}-{m:02}-{dd:02}")
}

/// World exchanges for the status-line clocks: (name, UTC offset hours in winter, open, close in local minutes).
pub const EXCHANGES: [(&str, i64, i64, i64); 6] = [
    ("NYSE", -5, 570, 960),
    ("LSE", 0, 480, 990),
    ("XETRA", 1, 540, 1050),
    ("WSE", 1, 540, 1020),
    ("TSE", 9, 540, 900),
    ("HKEX", 8, 570, 960),
];
