//! The tables beside the prices: the trading calendar, the asset list, splits and dividends.

use std::{
    collections::{BTreeMap, HashMap},
    sync::LazyLock,
};

use jiff::{ToSpan, civil::Date};
use norsty_alpaca::{
    Client,
    download::{AssetRow, DividendRow, SplitRow},
};
use norsty_market::time::ny_date;
use regex::Regex;

use crate::{
    layout::Layout,
    pq::{self, Col, Frame},
    store::StoreError,
};

const EXCHANGES: [&str; 5] = ["NYSE", "NASDAQ", "AMEX", "ARCA", "BATS"];

/// Names of papers that are neither common stock nor a fund.
static NOT_COMMON: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(warrants?|units?|rights?|preferred|depositary shares|notes due|debentures)\b",
    )
    .expect("a valid pattern")
});

/// Names of funds: Alpaca's list does not mark them.
static FUND: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(ETFs?|ETNs?|funds?|exchange[- ]traded|iShares|SPDR|ProShares|Direxion|iPath|ADRhedged|QQQ)\b",
    )
    .expect("a valid pattern")
});

/// A ticker the prices are asked by: assets that left the exchange also carry CUSIP-like
/// codes, which fail a whole request.
static TICKER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Z][A-Z0-9]{0,5}(\.[A-Z]{1,2})?$").expect("a valid pattern"));

fn hour(text: &str) -> String {
    let digits = text.replace(':', "");
    format!("{}:{}", digits.get(..2).unwrap_or("00"), digits.get(2..4).unwrap_or("00"))
}

/// Downloads the trading calendar, to the end of next year.
pub fn refresh_calendar(client: &Client, layout: &Layout) -> Result<(), StoreError> {
    let year = ny_date(norsty_market::clock::wall()).year();
    let rows = client.calendar(Date::constant(2015, 12, 1), Date::constant(year + 1, 12, 31))?;
    let column = |of: fn(&norsty_alpaca::download::CalendarRow) -> String| {
        Col::Str(rows.iter().map(|r| Some(of(r))).collect())
    };
    let table = Frame::new()
        .with("date", column(|r| r.date.clone()))
        .with("open", column(|r| hour(&r.open)))
        .with("close", column(|r| hour(&r.close)));
    Ok(pq::write(&layout.meta("calendar"), &table)?)
}

/// One row of the asset list.
#[derive(Debug, Clone)]
pub struct Asset {
    pub row: AssetRow,
    pub active: bool,
    pub first_seen: Option<Date>,
    /// The day it was first seen gone from the exchange, when it left while we looked.
    pub inactive_since: Option<Date>,
}

impl Asset {
    /// Whether its whole history is downloaded when nothing is stored of it.
    #[must_use]
    pub fn has_prices(&self) -> bool {
        TICKER.is_match(&self.row.symbol)
            && if self.active { self.row.tradable } else { !self.is_other_paper() }
    }

    /// Whether it is the common stock of a company: what a group of stocks is chosen from.
    #[must_use]
    pub fn is_stock(&self) -> bool {
        !self.is_fund() && !self.is_other_paper()
    }

    fn is_fund(&self) -> bool {
        // Only funds list on these two, and Cboe itself.
        let fund_exchange = ["ARCA", "BATS"].contains(&self.row.exchange.as_str());
        FUND.is_match(&self.row.name) || (fund_exchange && !self.row.name.ends_with("Inc."))
    }

    /// A warrant, a unit, a right, a preferred or a depositary share, a note.
    fn is_other_paper(&self) -> bool {
        // `BRK.B` is a class of common stock; `.U`, `.WS`, `.PRA` and the like are not.
        let class = self.row.symbol.split_once('.').map(|(_, class)| class);
        NOT_COMMON.is_match(&self.row.name) || !matches!(class, None | Some("A" | "B" | "C"))
    }
}

/// The stored asset list; empty before the first download.
pub fn assets(layout: &Layout) -> pq::Result<Vec<Asset>> {
    let path = layout.meta("assets");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let f = pq::read(&path, None, &[])?;
    let text = |name: &str| f.strs(name).into_iter().map(Option::unwrap_or_default);
    let mut names = text("name");
    let mut exchanges = text("exchange");
    let [tradable, fractionable, shortable] =
        ["tradable", "fractionable", "shortable"].map(|c| f.flags(c));
    let status = f.strs("status");
    let (first_seen, inactive_since) = (f.dates("first_seen"), f.dates("inactive_since"));
    Ok(text("symbol")
        .enumerate()
        .map(|(i, symbol)| Asset {
            row: AssetRow {
                symbol,
                name: names.next().unwrap_or_default(),
                exchange: exchanges.next().unwrap_or_default(),
                tradable: tradable[i],
                fractionable: fractionable[i],
                shortable: shortable[i],
            },
            active: status[i].as_deref() == Some("active"),
            first_seen: first_seen[i],
            inactive_since: inactive_since[i],
        })
        .collect())
}

/// Downloads the asset list. Stocks that left the exchange stay in it, with the day they
/// were first seen gone, so a backtest over the past still sees them.
pub fn refresh_assets(client: &Client, layout: &Layout) -> Result<(), StoreError> {
    let today = ny_date(norsty_market::clock::wall());
    let mut old: HashMap<String, Asset> =
        assets(layout)?.into_iter().map(|a| (a.row.symbol.clone(), a)).collect();
    let mut all: BTreeMap<String, Asset> = BTreeMap::new();
    for active in [true, false] {
        for row in client.assets(active)? {
            if all.contains_key(&row.symbol) || !EXCHANGES.contains(&row.exchange.as_str()) {
                continue;
            }
            let before = old.remove(&row.symbol);
            let since = before.as_ref().and_then(|b| b.inactive_since);
            let left_now = before.as_ref().is_some_and(|b| b.active).then_some(today);
            let asset = Asset {
                active,
                first_seen: before.and_then(|b| b.first_seen).or(Some(today)),
                inactive_since: if active { None } else { since.or(left_now) },
                row,
            };
            all.insert(asset.row.symbol.clone(), asset);
        }
    }
    // Gone from both lists.
    for (symbol, asset) in old {
        let inactive_since = asset.inactive_since.or(Some(today));
        all.insert(symbol, Asset { active: false, inactive_since, ..asset });
    }
    let text =
        |of: fn(&Asset) -> &str| Col::Str(all.values().map(|a| Some(of(a).to_owned())).collect());
    let flag = |of: fn(&Asset) -> bool| Col::Bool(all.values().map(|a| Some(of(a))).collect());
    let date = |of: fn(&Asset) -> Option<Date>| {
        Col::Date(all.values().map(|a| of(a).map(pq::days)).collect())
    };
    let table = Frame::new()
        .with("symbol", text(|a| &a.row.symbol))
        .with("name", text(|a| &a.row.name))
        .with("exchange", text(|a| &a.row.exchange))
        .with("tradable", flag(|a| a.row.tradable))
        .with("fractionable", flag(|a| a.row.fractionable))
        .with("shortable", flag(|a| a.row.shortable))
        .with("status", text(|a| if a.active { "active" } else { "inactive" }))
        .with("first_seen", date(|a| a.first_seen))
        .with("inactive_since", date(|a| a.inactive_since));
    Ok(pq::write(&layout.meta("assets"), &table)?)
}

fn splits_table(rows: &[SplitRow]) -> Frame {
    Frame::new()
        .with("symbol", Col::Str(rows.iter().map(|r| Some(r.symbol.clone())).collect()))
        .with("ex_date", Col::Date(rows.iter().map(|r| Some(pq::days(r.ex_date))).collect()))
        .with("ratio", Col::F64(rows.iter().map(|r| Some(r.ratio)).collect()))
}

fn dividends_table(rows: &[DividendRow]) -> Frame {
    Frame::new()
        .with("symbol", Col::Str(rows.iter().map(|r| Some(r.symbol.clone())).collect()))
        .with("ex_date", Col::Date(rows.iter().map(|r| Some(pq::days(r.ex_date))).collect()))
        .with("rate", Col::F64(rows.iter().map(|r| Some(r.rate)).collect()))
        .with("special", Col::Bool(rows.iter().map(|r| Some(r.special)).collect()))
        .with(
            "payable_date",
            Col::Date(rows.iter().map(|r| r.payable_date.map(pq::days)).collect()),
        )
}

/// Downloads the splits and dividends with ex-dates since `start`, and the ones announced
/// for the next three months.
pub fn refresh_actions(client: &Client, layout: &Layout, start: Date) -> Result<(), StoreError> {
    let today = ny_date(norsty_market::clock::wall());
    let end = today.saturating_add(90.days());
    let years: Vec<(Date, Date)> = (start.year()..=end.year())
        .map(|y| (Date::constant(y, 1, 1).max(start), Date::constant(y, 12, 31).min(end)))
        .collect();
    let (mut splits, mut dividends) = (Vec::new(), Vec::new());
    for year in client.parallel(&years, |(a, b)| client.corporate_actions(*a, *b)) {
        let (s, d) = year?;
        splits.extend(s);
        dividends.extend(d);
    }
    pq::upsert(&layout.meta("splits"), &splits_table(&splits), &["symbol", "ex_date"])?;
    // A regular and a special dividend may share an ex-date.
    let keys = ["symbol", "ex_date", "special"];
    Ok(pq::upsert(&layout.meta("dividends"), &dividends_table(&dividends), &keys)?)
}
