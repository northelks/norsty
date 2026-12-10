//! The news archive from Alpaca (Benzinga), full text, one file per month.
//!
//! The text is untrusted: it goes through the same cleaning as the live news (no markup, no
//! control characters, bounded length, http(s) links only) and is stored as data.
//! `available_at` is the moment the stored text existed (`updated_at`); readers must not
//! show an item before it.

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};
use norsty_search::clean::{clean_paragraphs, clean_text, safe_url};
use serde_json::Value;

use crate::IngestError;
use crate::client::DataClient;
use crate::jobs::JobDb;
use crate::layout::{Layout, d, news_start, ny_midnight, utc_iso};
use crate::write::merge_write;
use norsty_data::pq::{Col, Frame};

const MAX_HEADLINE: usize = 240;
const MAX_SUMMARY: usize = 600;
const MAX_CONTENT: usize = 20_000;

#[derive(Debug, Clone)]
pub struct Item {
    pub id: i64,
    pub created: i64,
    pub available_at: i64,
    pub headline: String,
    pub summary: String,
    pub content: String,
    pub author: String,
    pub source: String,
    pub url: String,
    pub symbols: Vec<String>,
    /// Why the text hygiene blocks the item from models (spec 1d.2), empty when clean: it
    /// is checked here on the raw HTML, before the markup is gone, and readers keep it from
    /// any model.
    pub hygiene: String,
}

fn epoch(v: &Value) -> Option<i64> {
    v.as_str()?.parse::<Timestamp>().ok().map(|t| t.as_second())
}

/// A cleaned item, or None when it has no id, time or headline.
pub fn parse_item(raw: &Value) -> Option<Item> {
    let created = epoch(&raw["created_at"])?;
    let updated = epoch(&raw["updated_at"]).unwrap_or(created);
    let id = raw["id"].as_i64().or_else(|| raw["id"].as_str().and_then(|s| s.parse().ok()))?;
    let s = |k: &str| raw[k].as_str().unwrap_or("");
    let headline = clean_text(s("headline"), MAX_HEADLINE);
    if headline.is_empty() {
        return None;
    }
    let symbols: Vec<String> = raw["symbols"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|x| norsty_core::symbols::resolve(x, |_| true).ok())
        .take(20)
        .collect();
    let raw_text = format!("{}\n{}\n{}", s("headline"), s("summary"), s("content"));
    let (_, hy) = norsty_search::hygiene::check(&raw_text);
    Some(Item {
        id,
        created,
        available_at: created.max(updated),
        headline,
        summary: clean_text(s("summary"), MAX_SUMMARY),
        content: clean_paragraphs(s("content"), MAX_CONTENT),
        author: clean_text(s("author"), 80),
        source: clean_text(s("source"), 40),
        url: safe_url(s("url")),
        symbols,
        hygiene: hy.why.join("; "),
    })
}

pub fn fetch(
    client: &DataClient,
    layout: &Layout,
    start: Timestamp,
    end: Timestamp,
) -> Result<usize, IngestError> {
    // Plan 6.11: the source gives raw items; the cleaning and the hygiene stay here.
    let rows = client
        .bars_source()
        .news_rows(client, &utc_iso(start), &utc_iso(end))
        .map_err(crate::client::from_fetch)?;
    let items: Vec<Item> = rows
        .into_iter()
        .filter_map(|r| {
            parse_item(&serde_json::json!({
                "id": r.id, "created_at": r.created_at, "updated_at": r.updated_at,
                "headline": r.headline, "summary": r.summary, "content": r.content,
                "author": r.author, "source": r.source, "url": r.url, "symbols": r.symbols,
            }))
        })
        .collect();
    // By (year, month) of first publication (UTC).
    let mut by: BTreeMap<(i16, i8), Vec<Item>> = BTreeMap::new();
    for it in items {
        let z = Timestamp::from_second(it.created)
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC);
        by.entry((z.year(), z.month())).or_default().push(it);
    }
    let mut total = 0;
    for ((y, m), rows) in by {
        let s = |f: &dyn Fn(&Item) -> String| Col::Str(rows.iter().map(|r| Some(f(r))).collect());
        let n = Frame::new()
            .with("id", Col::I64(rows.iter().map(|r| Some(r.id)).collect()))
            .with("created_at", Col::Ts(rows.iter().map(|r| Some(r.created)).collect()))
            .with("available_at", Col::Ts(rows.iter().map(|r| Some(r.available_at)).collect()))
            .with("headline", s(&|r| r.headline.clone()))
            .with("summary", s(&|r| r.summary.clone()))
            .with("content", s(&|r| r.content.clone()))
            .with("author", s(&|r| r.author.clone()))
            .with("source", s(&|r| r.source.clone()))
            .with("url", s(&|r| r.url.clone()))
            .with("symbols", Col::List(rows.iter().map(|r| Some(r.symbols.clone())).collect()))
            .with("hygiene", s(&|r| r.hygiene.clone()));
        merge_write(&n, &layout.news(y, m), &["id"], &["created_at", "id"], false)?;
        total += rows.len();
    }
    Ok(total)
}

pub fn plan(db: &JobDb, cutoff: Date) -> usize {
    let mut months = Vec::new();
    let (mut y, mut m) = (cutoff.year(), cutoff.month());
    let s = news_start();
    while (y, m) >= (s.year(), s.month()) {
        months.push((format!("{y:04}-{m:02}"), "month".to_string()));
        (y, m) = if m > 1 { (y, m - 1) } else { (y - 1, 12) };
    }
    db.plan("news", months)
}

pub fn month_job(
    client: &DataClient,
    layout: &Layout,
    month: &str,
    cutoff: Date,
) -> Result<usize, IngestError> {
    let (y, m) = month
        .split_once('-')
        .and_then(|(a, b)| Some((a.parse::<i16>().ok()?, b.parse::<i8>().ok()?)))
        .ok_or_else(|| IngestError::Other(format!("bad month {month}")))?;
    let utc = |day: Date| {
        day.to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .map_or(Timestamp::UNIX_EPOCH, |z| z.timestamp())
    };
    let start = utc(d(y, m, 1));
    let next = if m == 12 { d(y + 1, 1, 1) } else { d(y, m + 1, 1) };
    let end = utc(next).min(ny_midnight(cutoff.checked_add(1.day()).unwrap_or(cutoff)));
    if start < end { fetch(client, layout, start, end) } else { Ok(0) }
}

/// From three days before the mark (late edits arrive with the same id).
pub fn tail(
    client: &DataClient,
    layout: &Layout,
    since: Date,
    now: Timestamp,
) -> Result<usize, IngestError> {
    fetch(client, layout, ny_midnight(since.checked_sub(3.days()).unwrap_or(since)), now)
}
