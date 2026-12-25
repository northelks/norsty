//! The store as the Terminal and Claude see it: whether the keys work, the search of stocks,
//! the demo market. The downloads are in [`crate::api::download`], the news in [`crate::api::news`],
//! the filings in [`crate::api::sec`], what is stored in [`crate::api::sets`].

use std::path::Path;

use anyhow::bail;
use jiff::{ToSpan, civil::Date};
use norsty_data::{Layout, layout::DAILY, meta};
use norsty_market::time::{Ts, ny_date, ny_midnight};
use norsty_proto::data::{AccountStatus, Asset, Assets, DemoEnsured, KeySource, Status};
use serde_json::Value;

use crate::api::{Api, wait};

/// Whether to fetch before answering even when the stored copy is fresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    IfStale,
    Now,
}

/// The ticker `s` names.
pub fn check_symbol(s: &str) -> anyhow::Result<String> {
    norsty_market::ticker(s).ok_or_else(|| {
        norsty_proto::Error::new(
            norsty_proto::ErrorKind::BadArgument,
            format!("not a symbol: {}", s.escape_default()),
        )
        .into()
    })
}

/// Minutes of a timeframe the Data place offers.
pub(crate) fn tf_minutes(tf: &str) -> anyhow::Result<u32> {
    Ok(match tf {
        "1m" | "" => 1,
        "5m" => 5,
        "15m" => 15,
        "1h" => 60,
        "1d" => DAILY,
        _ => bail!("timeframe {tf}: one of 1m, 5m, 15m, 1h, 1d"),
    })
}

pub(crate) fn today() -> Date {
    ny_date(norsty_market::clock::wall())
}

/// The days from `from` to before `to` of a span of months (`YYYY-MM`); a `to` of `now` (or
/// none) ends today.
pub(crate) fn span(from: Option<&str>, to: Option<&str>) -> anyhow::Result<(Date, Date)> {
    let month = |text: &str| -> anyhow::Result<Date> {
        format!("{text}-01").parse().map_err(|_| anyhow::anyhow!("a month is YYYY-MM, not {text}"))
    };
    let tomorrow = today().tomorrow()?;
    let start = from.map_or_else(|| Ok(today().first_of_month()), month)?;
    let end = match to {
        None | Some("now" | "today" | "") => tomorrow,
        Some(text) => month(text)?.checked_add(1.month())?.min(tomorrow),
    };
    anyhow::ensure!(start < end, "the span {start} .. {end} is empty");
    Ok((start, end))
}

/// The same span as moments; everything when no month is given.
pub(crate) fn moments(from: Option<&str>, to: Option<&str>) -> anyhow::Result<(Ts, Ts)> {
    if from.is_none() && to.is_none() {
        return Ok((Ts::MIN, Ts::MAX));
    }
    let (start, end) = span(from.or(Some("1990-01")), to)?;
    Ok((ny_midnight(start), ny_midnight(end)))
}

/// Seconds since a file was written; `None` when it is missing.
pub(crate) fn age(path: &Path) -> Option<u64> {
    Some(path.metadata().ok()?.modified().ok()?.elapsed().ok()?.as_secs())
}

const DAY: u64 = 86_400;

impl Api {
    pub(crate) fn layout(&self) -> Layout {
        Layout::new(self.data())
    }

    pub(crate) fn is_demo(&self) -> bool {
        norsty_data::demo::is_demo(self.data())
    }

    /// The client of the downloads. A demo store takes no real data: it would mix into the
    /// made-up prices.
    pub fn alpaca(&self) -> anyhow::Result<norsty_alpaca::Client> {
        anyhow::ensure!(
            !self.is_demo(),
            "{} is the demo market: nothing is downloaded into it",
            self.data().display()
        );
        self.settings().alpaca()
    }

    /// Whether the Alpaca keys are set and the paper account answers.
    #[must_use]
    pub fn status(&self) -> Status {
        let settings = self.settings();
        let sources = crate::api::keys::sources()
            .into_iter()
            .filter(|(name, _)| name.starts_with("APCA_API"))
            .map(|(name, from)| KeySource { name: name.to_owned(), from: from.to_owned() })
            .collect();
        let keys = settings.alpaca_keys().is_some();
        let answer = self.paper_broker().and_then(|broker| {
            let broker = broker.ok_or_else(|| anyhow::anyhow!("no keys of the paper account"))?;
            Ok(wait(broker.account())??)
        });
        let (account, error) = match answer {
            Ok(account) => {
                let account = AccountStatus {
                    account: account.number,
                    status: account.status,
                    equity: account.equity,
                    currency: account.currency,
                    feed: settings.feed.clone(),
                    data: self.data().display().to_string(),
                };
                (Some(account), None)
            }
            Err(e) => (None, Some(e.to_string())),
        };
        Status { keys, ok: account.is_some(), sources, error, account }
    }

    /// Tradable US equities matching `query` by symbol or name, from the asset list of the
    /// day.
    pub fn assets(&self, query: &str, limit: usize) -> anyhow::Result<Assets> {
        let layout = self.layout();
        if !self.is_demo() && age(&layout.meta("assets")).is_none_or(|age| age > DAY) {
            meta::refresh_assets(&self.alpaca()?, &layout)?;
        }
        let query = query.trim().to_uppercase();
        let mut hits: Vec<(u8, meta::Asset)> = meta::assets(&layout)?
            .into_iter()
            .filter(|a| a.active && a.row.tradable)
            .filter_map(|a| {
                let rank = if a.row.symbol == query {
                    0
                } else if a.row.symbol.starts_with(&query) {
                    1
                } else if a.row.name.to_uppercase().contains(&query) {
                    2
                } else {
                    return None;
                };
                Some((rank, a))
            })
            .collect();
        hits.sort_by_key(|(rank, a)| (*rank, a.row.symbol.len()));
        let items = hits.into_iter().take(limit).map(|(_, a)| Asset {
            symbol: a.row.symbol,
            name: Some(a.row.name),
            exchange: Some(a.row.exchange),
        });
        Ok(Assets { query, items: items.collect() })
    }
}

/// The demo store at `dir`, built when it is not there yet.
pub fn demo_ensure(dir: &Path) -> anyhow::Result<DemoEnsured> {
    let built = norsty_data::demo::ensure(dir).map_err(anyhow::Error::msg)?;
    Ok(DemoEnsured { dir: dir.display().to_string(), built: built.is_some() })
}

pub(crate) fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}
