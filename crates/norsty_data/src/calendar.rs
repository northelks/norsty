//! The trading calendar as downloaded: the exchange's days with their regular close, one-off
//! closures too. The rules without it are in `norsty_market::sessions`.

use std::collections::BTreeMap;

use jiff::civil::{Date, Time, time};
use norsty_market::sessions::AFTER_HOURS;
use norsty_market::time::{Ts, ny_at, ny_date};

use crate::{layout::Layout, pq};

/// The downloaded trading days with their regular close (New York).
#[derive(Debug, Clone, Default)]
pub struct Calendar(BTreeMap<Date, Time>);

impl Calendar {
    pub fn load(layout: &Layout) -> pq::Result<Self> {
        let f = pq::read(&layout.meta("calendar"), Some(&["date", "close"]), &[])?;
        let rows = f.strs("date").into_iter().zip(f.strs("close"));
        Ok(Self(
            rows.filter_map(|(day, close)| {
                let close = close?;
                let (hour, minute) = close.split_once(':')?;
                let close = time(hour.parse().ok()?, minute.get(..2)?.parse().ok()?, 0, 0);
                Some((day?.parse().ok()?, close))
            })
            .collect(),
        ))
    }

    /// The regular close of a trading day.
    pub fn close(&self, day: Date) -> Option<Time> {
        self.0.get(&day).copied()
    }

    /// The trading days up to `last`, oldest first.
    pub fn until(&self, last: Date) -> impl DoubleEndedIterator<Item = Date> {
        self.0.range(..=last).map(|(day, _)| *day)
    }

    /// The latest trading day whose extended session ended twenty minutes before `now` (the
    /// free plan serves no bars of the latest fifteen).
    pub fn last_closed(&self, now: Ts) -> Option<Date> {
        self.0.range(..=ny_date(now)).rev().map(|(day, close)| (*day, *close)).find_map(
            |(day, close)| {
                let end = ny_at(day, close.hour(), close.minute()) + AFTER_HOURS * 60;
                (end + 20 * 60 <= now).then_some(day)
            },
        )
    }
}
