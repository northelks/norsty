//! Time: epoch seconds (UTC) everywhere inside, New York for exchange days and bars.
//!
//! A daily bar's time is midnight in New York; it is final at the regular close (16:00,
//! early-close days close sooner, so 16:00 is never too early).

use jiff::{Timestamp, ZonedDateTime, civil, tz::TimeZone};

/// Seconds since the epoch, UTC.
pub type Ts = i64;

/// The New York time zone (from the system tz database, bundled as a fallback).
pub fn ny() -> TimeZone {
    // Looked up once: `TimeZone::get` takes the database's lock on every call, which
    // serialises threads that convert many times (the intraday bars).
    static NY: std::sync::OnceLock<TimeZone> = std::sync::OnceLock::new();
    NY.get_or_init(|| {
        TimeZone::get("America/New_York").expect("America/New_York in the tz database")
    })
    .clone()
}

/// Midnight in New York of `day`, as epoch seconds.
pub fn ny_midnight(day: civil::Date) -> Ts {
    day.to_zoned_datetime(ny()).expect("valid New York date").timestamp().as_second()
}

/// A New York wall-clock time on `day`.
pub fn ny_at(day: civil::Date, hour: i8, minute: i8) -> Ts {
    day.at(hour, minute, 0, 0)
        .to_zoned_datetime(ny())
        .expect("valid New York time")
        .timestamp()
        .as_second()
}

/// The New York date of a moment.
pub fn ny_date(t: Ts) -> civil::Date {
    zoned(t).date()
}

/// A moment in New York.
pub fn zoned(t: Ts) -> ZonedDateTime {
    Timestamp::from_second(t).expect("timestamp in range").to_zoned_datetime(ny())
}

/// `YYYY-MM-DD HH:MM` in New York (the test vectors' format).
pub fn ny_minute_str(t: Ts) -> String {
    zoned(t).strftime("%Y-%m-%d %H:%M").to_string()
}

/// Parses `YYYY-MM-DD HH:MM` as New York wall time.
pub fn parse_ny_minute(s: &str) -> Option<Ts> {
    let dt: civil::DateTime = s.replace(' ', "T").parse().ok()?;
    Some(dt.to_zoned_datetime(ny()).ok()?.timestamp().as_second())
}

/// Parses a bound as the API takes it: a date (New York midnight), a date-time with an
/// offset (`2026-01-02T10:00:00-05:00`), or a bare date-time (New York wall time).
pub fn parse_bound(s: &str) -> Option<Ts> {
    let s = s.trim();
    // An offset first: a date-time string also parses as a `civil::Date` (its day).
    if let Ok(t) = s.parse::<Timestamp>() {
        return Some(t.as_second());
    }
    if s.len() == 10
        && let Ok(d) = s.parse::<civil::Date>()
    {
        return Some(ny_midnight(d));
    }
    let dt: civil::DateTime = s.replace(' ', "T").parse().ok()?;
    Some(dt.to_zoned_datetime(ny()).ok()?.timestamp().as_second())
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn midnight_follows_dst() {
        // Winter: UTC-5; summer: UTC-4.
        assert_eq!(ny_midnight(date(2026, 1, 5)) % 86400, 5 * 3600);
        assert_eq!(ny_midnight(date(2026, 7, 6)) % 86400, 4 * 3600);
        assert_eq!(ny_date(ny_midnight(date(2026, 3, 9))), date(2026, 3, 9));
    }

    #[test]
    fn minute_strings_round_trip() {
        let t = parse_ny_minute("2025-11-26 09:30").unwrap();
        assert_eq!(ny_minute_str(t), "2025-11-26 09:30");
        assert_eq!(parse_bound("2025-11-26"), Some(ny_midnight(date(2025, 11, 26))));
        assert_eq!(parse_bound("2025-11-26T14:30:00Z"), Some(t));
    }
}
