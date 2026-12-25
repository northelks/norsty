//! The downloads the user starts by hand: a stock's bars or news over a span of months, and
//! the bars of an open chart brought up to now.

use jiff::{ToSpan, civil::Date};
use norsty_alpaca::Client;
use norsty_data::{
    Adjust, Layout, SessionSel, Store, bars, calendar::Calendar, daily, ingest::HISTORY_START,
    layout::DAILY, meta, pq,
};
use norsty_market::time::{Ts, ny_date, ny_midnight};
use norsty_proto::data::{BarColumns, Bars, Downloaded, Refresh as Refreshed};
use norsty_proto::params::{DataKind, Span};

use crate::api::{
    Api,
    data::{Refresh, age, check_symbol, span, tf_minutes, today},
};

/// How a long call tells its client how far it got, and learns that it was cancelled.
pub trait Progress: Sync {
    /// `done` of `total` pieces are done; the last was `piece`.
    fn step(&self, done: usize, total: usize, piece: &str);
    fn cancelled(&self) -> bool;
}

/// No one watches.
#[derive(Debug, Clone, Copy)]
pub struct Silent;

impl Progress for Silent {
    fn step(&self, _done: usize, _total: usize, _piece: &str) {}

    fn cancelled(&self) -> bool {
        false
    }
}

/// The days cut at the first of each month, or of each year for daily bars.
fn pieces(start: Date, end: Date, by_year: bool) -> anyhow::Result<Vec<(Date, Date)>> {
    let mut out = Vec::new();
    let mut at = start;
    while at < end {
        let next = if by_year {
            Date::new(at.year() + 1, 1, 1)?
        } else {
            at.first_of_month().checked_add(1.month())?
        };
        out.push((at, next.min(end)));
        at = next;
    }
    Ok(out)
}

/// The trading calendar, downloaded again after a week.
fn calendar(client: &Client, layout: &Layout) -> anyhow::Result<Calendar> {
    const WEEK: u64 = 7 * 86_400;
    if age(&layout.meta("calendar")).is_none_or(|age| age > WEEK) {
        meta::refresh_calendar(client, layout)?;
    }
    Ok(Calendar::load(layout)?)
}

/// The last stored bar of a symbol in an intraday width.
fn last_stored(layout: &Layout, symbol: &str, minutes: u32) -> Option<Ts> {
    let (_, newest) = layout.intraday_files(minutes, symbol).pop()?;
    Some(pq::ts_range(&newest, "ts").ok()??.1)
}

fn columns(bars: norsty_market::Bars) -> BarColumns {
    BarColumns {
        time: bars.t,
        open: bars.o,
        high: bars.h,
        low: bars.l,
        close: bars.c,
        volume: bars.v,
    }
}

/// The most daily bars a chart gets: a little over ten years.
const DAILY_BARS: usize = 2600;

impl Api {
    /// The newest `limit` stored daily bars (split-adjusted) and as many minute bars (with the extended sessions)
    /// for the charts; with [`Refresh::Now`] brought up to now first. A failed refresh is in
    /// the answer, the stored bars still come.
    pub fn bars(&self, symbol: &str, limit: Option<usize>, refresh: Refresh) -> Bars {
        let refresh = match refresh {
            Refresh::IfStale => None,
            Refresh::Now => Some(
                self.refresh_bars(symbol)
                    .unwrap_or_else(|e| Refreshed::Failed { error: e.to_string() }),
            ),
        };
        let store = Store::open(self.data());
        let read = |tf, limit, session| {
            // A stock with nothing stored gives an empty chart.
            let bars = store.bars(symbol, tf, None, None, Some(limit), session, Adjust::Split);
            columns(bars.unwrap_or_default())
        };
        Bars {
            symbol: symbol.to_owned(),
            daily: read("1d", limit.unwrap_or(DAILY_BARS).min(DAILY_BARS), SessionSel::Rth),
            minutes: read("1m", limit.unwrap_or(12_000), SessionSel::Ext),
            refresh,
        }
    }

    /// Minutes from the last stored one, at most a month back; daily bars from the last
    /// stored one, of closed sessions only (the Terminal builds today's from the minutes).
    fn refresh_bars(&self, symbol: &str) -> anyhow::Result<Refreshed> {
        let (client, layout) = (self.alpaca()?, self.layout());
        let calendar = calendar(&client, &layout)?;
        let (today, symbols) = (today(), [symbol.to_owned()]);
        let month_ago = today.checked_sub(1.month())?;
        let from = last_stored(&layout, symbol, 1).map_or(month_ago, ny_date).max(month_ago);
        let minutes = client.bars(&symbols, 1, from, today.tomorrow()?)?;
        let minutes = bars::store(&layout, &calendar, 1, &minutes)?;
        let last = daily::last(&layout, symbol)?.map_or(HISTORY_START, ny_date);
        let days = client.bars(&symbols, DAILY, last, today)?;
        let days = bars::store(&layout, &calendar, DAILY, &days)?;
        Ok(Refreshed::Done {
            minutes: u64::try_from(minutes)?,
            daily: u64::try_from(days)?,
            from: from.to_string(),
            at: norsty_market::clock::wall(),
        })
    }

    /// One download into the store: bars of a timeframe, news or the company, over a span of
    /// months (`to` of `now` or none ends today). It goes in pieces (a month; a year of
    /// daily bars), each reported to `progress` when done, and stops before the next one when
    /// the call was cancelled, keeping what came.
    pub fn download(&self, what: &Span, progress: &dyn Progress) -> anyhow::Result<Downloaded> {
        let symbol = &check_symbol(&what.symbol)?;
        let timeframe = what.timeframe.as_deref().unwrap_or("1m");
        let minutes = match what.kind {
            DataKind::Bars => Some(tf_minutes(timeframe)?),
            DataKind::News => None,
            DataKind::Company => {
                let company = self.company(symbol, Refresh::Now)?;
                return Ok(Downloaded {
                    ok: true,
                    kind: what.kind.name().to_owned(),
                    symbol: company.symbol,
                    timeframe: None,
                    from: None,
                    to: None,
                    rows: u64::try_from(company.filings.len())?,
                });
            }
        };
        let (mut start, end) = span(what.from.as_deref(), what.to.as_deref())?;
        let (client, layout) = (self.alpaca()?, self.layout());
        if minutes == Some(DAILY) && daily::last(&layout, symbol)?.is_none() {
            // The first daily bars of a stock are its whole history: `norsty ingest daily`
            // only adds days to the stocks it finds.
            start = HISTORY_START;
        }
        let parts = pieces(start, end, minutes == Some(DAILY))?;
        let calendar = calendar(&client, &layout)?;
        let symbols = [symbol.to_owned()];
        let mut rows = 0;
        for (done, (from, to)) in parts.iter().enumerate() {
            if progress.cancelled() {
                return Err(norsty_proto::Error::new(
                    norsty_proto::ErrorKind::Cancelled,
                    format!("cancelled after {done} of {} pieces; {rows} rows kept", parts.len()),
                )
                .into());
            }
            rows += match minutes {
                Some(minutes) => {
                    let fetched = client.bars(&symbols, minutes, *from, *to)?;
                    // Today's daily bar is still forming.
                    let closed = |t: Ts| minutes < DAILY || t < ny_midnight(today());
                    let fetched: Vec<_> = fetched.into_iter().filter(|b| closed(b.time)).collect();
                    bars::store(&layout, &calendar, minutes, &fetched)?
                }
                None => self.fetch_news(&client, symbol, *from, *to)?,
            };
            progress.step(done + 1, parts.len(), &from.to_string());
        }
        Ok(Downloaded {
            ok: true,
            kind: what.kind.name().to_owned(),
            symbol: symbol.clone(),
            timeframe: minutes.map(|_| timeframe.to_owned()),
            from: Some(start.to_string()),
            to: Some(end.to_string()),
            rows: u64::try_from(rows)?,
        })
    }
}
