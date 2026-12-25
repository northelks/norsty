//! A stock's news, asked for when the user opens it.

use jiff::{ToSpan, civil::Date};
use norsty_alpaca::Client;
use norsty_data::news;
use norsty_proto::data::{News, NewsItem};

use crate::api::{
    Api,
    data::{Refresh, today},
};

/// Seconds the stored news of a stock stay fresh.
const FRESH: i64 = 30 * 60;

impl Api {
    pub(crate) fn fetch_news(
        &self,
        client: &Client,
        symbol: &str,
        from: Date,
        to: Date,
    ) -> anyhow::Result<usize> {
        let rows = client.news(symbol, from, to)?;
        news::News::open(self.data())?.add(symbol, &rows, norsty_market::clock::wall())?;
        Ok(rows.len())
    }

    /// The stored news of a symbol, newest first; the last two weeks are fetched first when
    /// they were not lately. A failed fetch is in the answer, the stored items still come.
    pub fn news(
        &self,
        symbol: &str,
        limit: Option<usize>,
        refresh: Refresh,
    ) -> anyhow::Result<News> {
        if self.is_demo() {
            // News is licensed, and news about a real company is never made up.
            let error = Some("no news in the MVP demo".to_owned());
            return Ok(News { symbol: symbol.to_owned(), items: Vec::new(), error });
        }
        let stored = news::News::open(self.data())?;
        let asked = stored.asked(symbol)?;
        let fresh = asked.is_some_and(|at| norsty_market::clock::wall() - at < FRESH);
        let mut error = None;
        if refresh == Refresh::Now || !fresh {
            let (from, to) = (today().checked_sub(14.days())?, today().tomorrow()?);
            let fetched = self.alpaca().and_then(|c| self.fetch_news(&c, symbol, from, to));
            error = fetched.err().map(|e| e.to_string());
        }
        let items = stored.latest(symbol, limit.unwrap_or(200))?.into_iter().map(|row| NewsItem {
            id: Some(row.id),
            time: row.time,
            headline: Some(row.headline),
            summary: Some(row.summary),
            source: Some(row.source),
            url: Some(row.url),
            symbols: Some(row.symbols),
            author: Some(row.author),
        });
        Ok(News { symbol: symbol.to_owned(), items: items.collect(), error })
    }
}
