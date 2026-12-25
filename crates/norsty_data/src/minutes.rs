//! Intraday bars of any width, folded from the stored 1- and 5-minute ones: the hot path of
//! every intraday chart and backtest.
//!
//! The 5-minute files hold years, the 1-minute ones the last weeks of a stock whose chart was
//! open. A width of whole five minutes comes from the first, and from the second where they
//! begin or end the first.

use std::path::PathBuf;

use norsty_market::{
    Bars,
    time::{Ts, ny_at, ny_date, ny_midnight},
};
use rayon::prelude::*;

use crate::{
    bars::PRICE_SCALE,
    calendar::Calendar,
    pq::{self, Prune, Result},
    store::{Agg, Factor, SessionSel},
};

/// The bars wanted of one symbol.
#[derive(Debug)]
pub(crate) struct Wanted<'a> {
    /// The files of 1-minute and of 5-minute bars, oldest first.
    pub ones: &'a [PathBuf],
    pub fives: &'a [PathBuf],
    /// Minutes of a wanted bar.
    pub minutes: u32,
    pub from: Option<Ts>,
    pub to: Option<Ts>,
    pub session: SessionSel,
    pub factor: &'a Factor,
}

/// The stored bars of one file that are wanted, adjusted.
fn read_one(wanted: &Wanted<'_>, file: &PathBuf) -> Result<Bars> {
    let mut out = Bars::default();
    let cols = ["ts", "o", "h", "l", "c", "v", "session"];
    pq::scan(file, Some(&cols), &[Prune::TsRange("ts", wanted.from, wanted.to)], |f| {
        let [o, h, l, c, v] = ["o", "h", "l", "c", "v"].map(|name| f.f64n(name));
        let sessions = f.texts("session");
        for (i, time) in f.i64s("ts").into_iter().enumerate() {
            let Some(t) = time else { continue };
            let session = sessions.value(i);
            if wanted.from.is_some_and(|from| t < from)
                || wanted.to.is_some_and(|to| t >= to)
                || (wanted.session == SessionSel::Rth && session != "rth")
            {
                continue;
            }
            let k = wanted.factor.at(t);
            let price = |x: f64| x / PRICE_SCALE / k;
            out.push(t, price(o[i]), price(h[i]), price(l[i]), price(c[i]), v[i] * k);
            out.s.push(session.to_owned());
        }
        Ok(())
    })?;
    Ok(out)
}

/// The stored bars of `files`, oldest first.
fn read_all(wanted: &Wanted<'_>, files: &[PathBuf]) -> Result<Bars> {
    let years: Vec<Bars> =
        files.par_iter().map(|file| read_one(wanted, file)).collect::<Result<_>>()?;
    Ok(years.into_iter().fold(Bars::default(), joined))
}

fn joined(mut first: Bars, mut then: Bars) -> Bars {
    first.t.append(&mut then.t);
    first.o.append(&mut then.o);
    first.h.append(&mut then.h);
    first.l.append(&mut then.l);
    first.c.append(&mut then.c);
    first.v.append(&mut then.v);
    first.s.append(&mut then.s);
    first
}

/// The bars wanted, oldest first.
pub(crate) fn read(wanted: &Wanted<'_>, calendar: &Calendar) -> Result<Bars> {
    let ones = read_all(wanted, wanted.ones)?;
    if wanted.minutes == 1 {
        return Ok(ones);
    }
    let fives = read_all(wanted, wanted.fives)?;
    let stored = match (fives.t.first(), fives.t.last()) {
        (Some(first), Some(last)) => {
            let before = ones.prefix(ones.t.partition_point(|t| t < first));
            let after = ones.tail(ones.len() - ones.t.partition_point(|t| *t < last + 300));
            joined(joined(before, fives), after)
        }
        _ => ones,
    };
    Ok(fold(&stored, wanted.minutes, calendar))
}

/// 2000-01-03 09:30 New York: the buckets of every width count from here.
const ORIGIN: Ts = 946_909_800;

/// Folds bars into wider ones of `minutes`. A bar starts at its bucket, or at its session
/// when that starts later (04:00, 09:30, the day's close), and never holds two sessions.
fn fold(stored: &Bars, minutes: u32, calendar: &Calendar) -> Bars {
    let width = i64::from(minutes) * 60;
    let mut out = Bars::default();
    let mut open: Option<(Ts, Agg)> = None;
    let close = |out: &mut Bars, bar: Option<(Ts, Agg)>| {
        if let Some((t, bar)) = bar {
            out.push(t, bar.open, bar.high, bar.low, bar.close, bar.volume);
        }
    };
    // The starts of the three sessions of the day in hand.
    let mut day = (Ts::MAX, Ts::MIN, [Ts::MIN; 3]);
    for i in 0..stored.len() {
        let t = stored.t[i];
        if t < day.0 || t >= day.1 {
            let date = ny_date(t);
            let after = calendar.close(date).map(|c| ny_at(date, c.hour(), c.minute()));
            let starts = [ny_at(date, 4, 0), ny_at(date, 9, 30), after.unwrap_or(Ts::MIN)];
            day = (ny_midnight(date), date.tomorrow().map_or(Ts::MAX, ny_midnight), starts);
        }
        let session = match stored.s[i].as_str() {
            "pre" => day.2[0],
            "rth" => day.2[1],
            _ => day.2[2],
        };
        let start = (ORIGIN + (t - ORIGIN).div_euclid(width) * width).max(session);
        let bar = Agg::new(stored.o[i], stored.h[i], stored.l[i], stored.c[i], stored.v[i]);
        match &mut open {
            Some((at, whole)) if *at == start && out.s.last() == Some(&stored.s[i]) => {
                whole.add(&bar);
            }
            _ => {
                close(&mut out, open.take());
                open = Some((start, bar));
                out.s.push(stored.s[i].clone());
            }
        }
    }
    close(&mut out, open);
    out
}
