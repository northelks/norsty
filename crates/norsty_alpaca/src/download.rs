//! What the local store asks of Alpaca: prices, news, the calendar, the asset list, splits
//! and dividends, each as plain rows.

use jiff::civil::Date;
use norsty_market::time::{Ts, ny_midnight};
use serde_json::Value;

use crate::{BrokerError, client::Client};

/// The free plan has no SIP data for the last 15 minutes: a request never reaches into them.
const DELAY: Ts = 16 * 60;

/// One raw (unadjusted) bar.
#[derive(Debug, Clone, PartialEq)]
pub struct BarRow {
    pub symbol: String,
    /// The bar's start.
    pub time: Ts,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    /// Trades in the bar.
    pub trades: Option<i64>,
    /// The volume-weighted price.
    pub vwap: Option<f64>,
}

/// One news item, its text as it came: untrusted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewsRow {
    pub id: i64,
    /// When this text existed: its last edit, not its first publication.
    pub time: Ts,
    pub headline: String,
    pub summary: String,
    pub author: String,
    pub source: String,
    pub url: String,
    pub symbols: Vec<String>,
}

/// A trading day and its hours (`HH:MM` or `HHMM`, New York).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CalendarRow {
    pub date: String,
    pub open: String,
    pub close: String,
}

/// A US equity.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AssetRow {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub tradable: bool,
    pub fractionable: bool,
    pub shortable: bool,
}

/// A split: new shares for an old one (4.0 for 4:1, 0.125 for 1:8), on its ex-date.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitRow {
    pub symbol: String,
    pub ex_date: Date,
    pub ratio: f64,
}

/// A cash dividend a share.
#[derive(Debug, Clone, PartialEq)]
pub struct DividendRow {
    pub symbol: String,
    pub ex_date: Date,
    pub rate: f64,
    pub special: bool,
    pub payable_date: Option<Date>,
}

fn utc(t: Ts) -> String {
    jiff::Timestamp::from_second(t).unwrap_or(jiff::Timestamp::UNIX_EPOCH).to_string()
}

fn rows(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

fn text(row: &Value, name: &str) -> String {
    row[name].as_str().unwrap_or_default().to_owned()
}

fn time(row: &Value, name: &str) -> Option<Ts> {
    Some(row[name].as_str()?.parse::<jiff::Timestamp>().ok()?.as_second())
}

fn date(row: &Value, name: &str) -> Option<Date> {
    row[name].as_str()?.parse().ok()
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.parse().ok())
}

/// Alpaca's name of a bar's width.
fn timeframe(minutes: u32) -> String {
    match minutes {
        1440 => "1Day".to_owned(),
        60 => "1Hour".to_owned(),
        m => format!("{m}Min"),
    }
}

impl Client {
    /// Raw bars of `symbols` from the day `start` to before the day `end` (New York), with
    /// the extended sessions when they are intraday.
    pub fn bars(
        &self,
        symbols: &[String],
        minutes: u32,
        start: Date,
        end: Date,
    ) -> Result<Vec<BarRow>, BrokerError> {
        let until = ny_midnight(end).min(norsty_market::clock::wall() - DELAY);
        let from = ny_midnight(start);
        let mut out = Vec::new();
        if from >= until {
            return Ok(out);
        }
        let params = [
            ("symbols", symbols.join(",")),
            ("timeframe", timeframe(minutes)),
            ("start", utc(from)),
            ("end", utc(until)),
            ("feed", "sip".to_owned()),
            ("adjustment", "raw".to_owned()),
            ("limit", "10000".to_owned()),
        ];
        self.pages(&format!("{}/v2/stocks/bars", self.data_url), &params, |page| {
            for (symbol, bars) in page["bars"].as_object().into_iter().flatten() {
                out.extend(rows(bars).filter_map(|b| {
                    let f = |name: &str| b[name].as_f64().unwrap_or_default();
                    Some(BarRow {
                        symbol: symbol.clone(),
                        time: time(b, "t")?,
                        open: f("o"),
                        high: f("h"),
                        low: f("l"),
                        close: f("c"),
                        volume: f("v"),
                        trades: b["n"].as_i64(),
                        vwap: b["vw"].as_f64(),
                    })
                }));
            }
        })?;
        Ok(out)
    }

    /// The news of `symbol` published from the day `start` to before the day `end`.
    pub fn news(&self, symbol: &str, start: Date, end: Date) -> Result<Vec<NewsRow>, BrokerError> {
        let params = [
            ("symbols", symbol.to_owned()),
            ("start", utc(ny_midnight(start))),
            ("end", utc(ny_midnight(end).min(norsty_market::clock::wall()))),
            ("limit", "50".to_owned()),
            ("sort", "asc".to_owned()),
            ("include_content", "false".to_owned()),
        ];
        let mut out = Vec::new();
        self.pages(&format!("{}/v1beta1/news", self.data_url), &params, |page| {
            out.extend(rows(&page["news"]).filter_map(|n| {
                let created = time(n, "created_at")?;
                Some(NewsRow {
                    id: n["id"].as_i64()?,
                    time: time(n, "updated_at").map_or(created, |updated| updated.max(created)),
                    headline: text(n, "headline"),
                    summary: text(n, "summary"),
                    author: text(n, "author"),
                    source: text(n, "source"),
                    url: text(n, "url"),
                    symbols: rows(&n["symbols"])
                        .filter_map(|s| s.as_str().map(str::to_owned))
                        .collect(),
                })
            }));
        })?;
        Ok(out)
    }

    /// The trading days from `start` to `end`.
    pub fn calendar(&self, start: Date, end: Date) -> Result<Vec<CalendarRow>, BrokerError> {
        let params = [("start", start.to_string()), ("end", end.to_string())];
        let list = self.get(&format!("{}/v2/calendar", self.trading_url), &params)?;
        Ok(rows(&list)
            .map(|r| CalendarRow {
                date: text(r, "date"),
                open: text(r, "open"),
                close: text(r, "close"),
            })
            .collect())
    }

    /// US equities listed now (`active`), or not any more.
    pub fn assets(&self, active: bool) -> Result<Vec<AssetRow>, BrokerError> {
        let status = if active { "active" } else { "inactive" };
        let params = [("status", status.to_owned()), ("asset_class", "us_equity".to_owned())];
        let list = self.get(&format!("{}/v2/assets", self.trading_url), &params)?;
        let flag = |r: &Value, name: &str| r[name].as_bool().unwrap_or(false);
        Ok(rows(&list)
            .map(|r| AssetRow {
                symbol: text(r, "symbol"),
                name: text(r, "name"),
                exchange: text(r, "exchange"),
                tradable: flag(r, "tradable"),
                fractionable: flag(r, "fractionable"),
                shortable: flag(r, "shortable"),
            })
            .collect())
    }

    /// Splits and cash dividends with ex-dates from `start` to `end`.
    pub fn corporate_actions(
        &self,
        start: Date,
        end: Date,
    ) -> Result<(Vec<SplitRow>, Vec<DividendRow>), BrokerError> {
        let params = [
            ("types", "forward_split,reverse_split,cash_dividend".to_owned()),
            ("start", start.to_string()),
            ("end", end.to_string()),
            ("limit", "1000".to_owned()),
        ];
        let (mut splits, mut dividends) = (Vec::new(), Vec::new());
        self.pages(&format!("{}/v1/corporate-actions", self.data_url), &params, |page| {
            let actions = &page["corporate_actions"];
            let all = rows(&actions["forward_splits"]).chain(rows(&actions["reverse_splits"]));
            splits.extend(all.filter_map(|r| {
                let (old, new) = (number(&r["old_rate"])?, number(&r["new_rate"])?);
                (old > 0.0 && new > 0.0).then_some(SplitRow {
                    symbol: text(r, "symbol"),
                    ex_date: date(r, "ex_date")?,
                    ratio: new / old,
                })
            }));
            dividends.extend(rows(&actions["cash_dividends"]).filter_map(|r| {
                Some(DividendRow {
                    symbol: text(r, "symbol"),
                    ex_date: date(r, "ex_date")?,
                    rate: number(&r["rate"])?,
                    special: r["special"].as_bool().unwrap_or(false),
                    payable_date: date(r, "payable_date"),
                })
            }));
        })?;
        Ok((splits, dividends))
    }
}
