//! The data store and the account's status (A2, part 2): what the Terminal's Data place,
//! charts and Company window read, and the downloads the user starts. Nothing downloads by
//! itself: the user picks a symbol, a kind and a span of months.
//!
//! 1m and daily bars go to the store the backtests read (`bars/tf=1`, `daily.parquet`);
//! 5m, 15m and 1h bars to their own trees; news and SEC EDGAR sets to `lab/` as JSON. The
//! internal functions build JSON as they always did; each method of [`Api`] returns it as
//! its `norsty_proto` type, so a shape that drifts is an error here.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail};
use jiff::ToSpan;
use jiff::civil::Date;
use norsty_data::pq;
use norsty_ingest::client::DataClient;
use norsty_ingest::layout::{Calendar, Layout, ny_day, ny_midnight, utc_iso};
use norsty_proto::data::{
    Assets, Bars, Company, DemoEnsured, Downloaded, Ladder, Listing, News, Removed, Status,
};
use serde_json::{Value, json};

use crate::Api;

/// Why SEC is not asked: it wants automated clients to name themselves with an address.
const NO_SEC_UA: &str = "set NORSTY_SEC_USER_AGENT in .env, e.g. 'Norsty research you@example.com'";

/// The answer as its proto type.
fn typed<T: serde::de::DeserializeOwned>(value: Value) -> anyhow::Result<T> {
    Ok(serde_json::from_value(value)?)
}

/// What a download is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bars,
    News,
}

/// Whether to fetch before answering even when the stored copy is fresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    IfStale,
    Now,
}

impl Api {
    /// Whether the Alpaca keys are set and the paper account answers.
    #[must_use]
    pub fn status(&self) -> Status {
        let value = status(self.settings());
        // `status` builds every field it names; a failure here is a defect, shown as one.
        typed(value.clone()).unwrap_or_else(|e| Status {
            keys: value["keys"].as_bool().unwrap_or(false),
            ok: false,
            sources: Vec::new(),
            error: Some(format!("status does not fit its type: {e}")),
            account: None,
        })
    }

    /// Tradable US equities matching `query` by symbol or name.
    pub fn assets(&self, query: &str, limit: usize) -> anyhow::Result<Assets> {
        typed(assets(self.settings(), query, limit)?)
    }

    /// The stored news of a symbol, newest first, fetched first when stale.
    pub fn news(
        &self,
        symbol: &str,
        limit: Option<usize>,
        refresh: Refresh,
    ) -> anyhow::Result<News> {
        typed(news(self.settings(), symbol, limit, refresh == Refresh::Now)?)
    }

    /// The stored daily and minute bars for the charts; with [`Refresh::Now`] brought up to
    /// now first (a failed refresh is reported in the answer, the stored bars still come).
    pub fn bars(
        &self,
        symbol: &str,
        limit: Option<usize>,
        refresh: Refresh,
    ) -> anyhow::Result<Bars> {
        let settings = self.settings();
        let mut value = stored_bars(settings, symbol, limit)?;
        if refresh == Refresh::Now {
            value["refresh"] = refresh_bars(settings, symbol)
                .unwrap_or_else(|e| json!({ "error": e.to_string() }));
        }
        typed(value)
    }

    /// The SEC profile and the recent filings, fetched when missing or stale.
    pub fn company(&self, symbol: &str, refresh: Refresh) -> anyhow::Result<Company> {
        typed(company(self.settings(), symbol, refresh == Refresh::Now)?)
    }

    /// What the store holds; with a symbol, its sets with their exact months.
    pub fn list(&self, only: Option<&str>) -> anyhow::Result<Listing> {
        typed(list(self.settings(), only))
    }

    /// One download into the store: bars of a timeframe or news, over a span of months
    /// (`YYYY-MM`; `to` of `now` or none ends today).
    pub fn download(
        &self,
        kind: Kind,
        symbol: &str,
        timeframe: &str,
        from: Option<&str>,
        to: Option<&str>,
    ) -> anyhow::Result<Downloaded> {
        self.download_with(kind, symbol, timeframe, from, to, &Silent)
    }

    /// [`Api::download`] in pieces (a month; a year of daily bars), each reported to
    /// `progress` when done; it stops before the next piece once `progress` says the call
    /// was cancelled, keeping what came, with a `Cancelled` error.
    pub fn download_with(
        &self,
        kind: Kind,
        symbol: &str,
        timeframe: &str,
        from: Option<&str>,
        to: Option<&str>,
        progress: &dyn Progress,
    ) -> anyhow::Result<Downloaded> {
        let settings = self.settings();
        let minutes = match kind {
            Kind::Bars => Some(tf_minutes(timeframe)?),
            Kind::News => None,
        };
        let (start, end) = span(from, to)?;
        let parts = pieces(start, end, minutes == Some(1440))?;
        let mut connection: Option<(DataClient, Layout)> = None;
        let mut rows = 0usize;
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
                    if connection.is_none() {
                        connection = Some((client(settings)?, layout(settings)));
                    }
                    let Some((client, layout)) = &connection else { continue };
                    fetch_into(client, layout, symbol, minutes, *from, *to)?
                }
                None => fetch_news(settings, symbol, *from, *to)?,
            };
            progress.step(done + 1, parts.len(), &from.to_string());
        }
        Ok(Downloaded {
            ok: true,
            kind: match kind {
                Kind::Bars => "bars".to_owned(),
                Kind::News => "news".to_owned(),
            },
            symbol: symbol.to_owned(),
            timeframe: minutes.map(|_| timeframe.to_owned()),
            from: start.to_string(),
            to: end.to_string(),
            rows: u64::try_from(rows)?,
        })
    }

    /// Removes a set, or the months of one: `kind` is bars, news or company.
    pub fn remove(
        &self,
        kind: &str,
        symbol: &str,
        timeframe: &str,
        from: Option<&str>,
        to: Option<&str>,
    ) -> anyhow::Result<Removed> {
        typed(rm(self.settings(), kind, symbol, timeframe, from, to)?)
    }

    /// The box ladder of a symbol's daily closes.
    pub fn ladder(&self, symbol: &str, from: Option<&str>) -> anyhow::Result<Ladder> {
        typed(box_ladder(self.settings(), symbol, from)?)
    }

    /// The demo store at `dir`, built when it is not there yet.
    pub fn demo_ensure(&self, dir: &Path) -> anyhow::Result<DemoEnsured> {
        let built = norsty_data::demo::ensure(dir).map_err(anyhow::Error::msg)?;
        Ok(DemoEnsured { dir: dir.display().to_string(), built: built.is_some() })
    }

    /// Copies the SEC data of the demo's stocks into the demo store at `dir` (a maintainer's
    /// step, with a real store's settings).
    pub fn demo_sec(&self, dir: &str) -> anyhow::Result<Value> {
        demo_sec(self.settings(), dir)
    }
}

fn layout(s: &norsty_core::config::Settings) -> Layout {
    Layout::new(&s.data)
}

fn lab_dir(s: &norsty_core::config::Settings) -> PathBuf {
    s.data.join("lab")
}

fn client(s: &norsty_core::config::Settings) -> anyhow::Result<DataClient> {
    // A synthetic demo store never takes real bars: they would mix into its made-up series.
    anyhow::ensure!(
        !norsty_data::demo::is_demo(&s.data),
        "{} is a synthetic demo store: nothing is downloaded into it",
        s.data.display()
    );
    let ep = norsty_alpaca::download::endpoint(s).map_err(|e| anyhow!(e))?;
    DataClient::new(ep, None).map_err(|e| anyhow!(e.to_string()))
}

fn today() -> Date {
    ny_day(crate::wall_now())
}

/// `2025-03` as the first day of that month.
fn month_start(m: &str) -> anyhow::Result<Date> {
    let (y, mo) = m.split_once('-').ok_or_else(|| anyhow!("a month is YYYY-MM, not {m}"))?;
    Ok(Date::new(y.parse()?, mo.parse()?, 1)?)
}

/// `[start, end)` of a span of months; `to` of `now` (or none) ends tomorrow.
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

/// `[start, end)` cut at the first of each month, or of each year for daily bars.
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

fn span(from: Option<&str>, to: Option<&str>) -> anyhow::Result<(Date, Date)> {
    let tomorrow = today().checked_add(1.day())?;
    let start = match from {
        Some(f) => month_start(f)?,
        None => today().first_of_month(),
    };
    let end = match to {
        None | Some("now" | "today" | "") => tomorrow,
        Some(t) => month_start(t)?.checked_add(1.month())?.min(tomorrow),
    };
    if start >= end {
        bail!("the span {start} .. {end} is empty");
    }
    Ok((start, end))
}

pub fn check_symbol(s: &str) -> anyhow::Result<String> {
    let s = s.trim().to_uppercase();
    if s.is_empty() || s.len() > 12 || !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.') {
        return Err(norsty_proto::Error::new(
            norsty_proto::ErrorKind::BadArgument,
            format!("not a symbol: {s}"),
        )
        .into());
    }
    Ok(s)
}

fn calendar(c: &DataClient, l: &Layout) -> anyhow::Result<Calendar> {
    let fresh = std::fs::metadata(l.meta_file("calendar"))
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 7 * 86_400));
    if !fresh {
        norsty_ingest::meta::refresh_calendar(c, l).map_err(|e| anyhow!(e.to_string()))?;
    }
    Calendar::load(l).map_err(|e| anyhow!(e.to_string()))
}

/// Minutes of a timeframe the Data place offers.
fn tf_minutes(tf: &str) -> anyhow::Result<u32> {
    Ok(match tf {
        "1m" | "" => 1,
        "5m" => 5,
        "15m" => 15,
        "1h" => 60,
        "1d" => 1440,
        _ => bail!("timeframe {tf}: one of 1m, 5m, 15m, 1h, 1d"),
    })
}

fn alpaca_tf(minutes: u32) -> &'static str {
    match minutes {
        1 => "1Min",
        5 => "5Min",
        15 => "15Min",
        60 => "1Hour",
        _ => "1Day",
    }
}

fn file_bytes(p: &Path) -> u64 {
    std::fs::metadata(p).map_or(0, |m| m.len())
}

fn dir_bytes(p: &Path) -> u64 {
    std::fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            let p = e.path();
            if p.is_dir() { dir_bytes(&p) } else { file_bytes(&p) }
        })
        .sum()
}

fn month_of(ts: i64) -> String {
    jiff::Timestamp::from_second(ts)
        .map(|t| t.to_zoned_datetime(norsty_core::time::ny()).strftime("%Y-%m").to_string())
        .unwrap_or_default()
}

fn status(s: &norsty_core::config::Settings) -> Value {
    let keys = s.alpaca_keys().is_some();
    let sources: Vec<Value> = norsty_core::config::Settings::key_sources()
        .into_iter()
        .filter(|(n, _)| n.starts_with("APCA_API"))
        .map(|(n, from)| json!({"name": n, "from": from}))
        .collect();
    if !keys {
        return json!({"keys": false, "ok": false, "sources": sources, "error": "no keys"});
    }
    match crate::account::paper_get(s, "/v2/account") {
        Ok(a) => json!({
            "keys": true, "ok": true, "sources": sources,
            "account": a["account_number"], "status": a["status"],
            "equity": a["equity"], "currency": a["currency"], "paper": true,
            "feed": s.feed, "data": s.data,
        }),
        Err(e) => json!({"keys": true, "ok": false, "sources": sources, "error": e.to_string()}),
    }
}

// ── bars ──────────────────────────────────────────────────────────────────────────────

/// Downloads `[start, end)` of `minutes` bars of `sym` into the store.
fn fetch_into(
    c: &DataClient,
    l: &Layout,
    sym: &str,
    minutes: u32,
    start: Date,
    end: Date,
) -> anyhow::Result<usize> {
    let syms = [sym.to_string()];
    let raw = norsty_ingest::bars::fetch(c, &syms, alpaca_tf(minutes), start, end)
        .map_err(|e| anyhow!(e.to_string()))?;
    let n = match minutes {
        1440 => {
            norsty_ingest::write::daily_upsert(&l.daily(), &norsty_ingest::write::raw_frame(&raw))
                .map_err(|e| anyhow!(e.to_string()))?;
            raw.len()
        }
        1 => {
            let cal = calendar(c, l)?;
            norsty_ingest::bars::minutes_of(l, &cal, &raw).map_err(|e| anyhow!(e.to_string()))?
        }
        m => {
            let cal = calendar(c, l)?;
            norsty_ingest::bars::intraday_of(l, &cal, &raw, m)
                .map_err(|e| anyhow!(e.to_string()))?
        }
    };
    Ok(n)
}

/// The last stored bar time of `sym` in a timeframe, if any.
fn last_stored(l: &Layout, sym: &str, minutes: u32) -> Option<i64> {
    if minutes == 1440 {
        let f = norsty_data::daily::read(
            &l.daily(),
            Some(&["symbol", "ts"]),
            &[pq::Prune::StrIn("symbol".into(), vec![sym.to_owned()])],
        )
        .ok()?;
        let syms = f.strs("symbol");
        let ts = f.ints("ts");
        return (0..f.len())
            .filter(|&i| syms[i].as_deref() == Some(sym))
            .filter_map(|i| ts[i])
            .max();
    }
    let mut years: Vec<PathBuf> = intraday_files(l, sym, minutes);
    years.sort();
    let last = years.last()?;
    pq::ts_range(last, "ts").ok().flatten().map(|(_, b)| b)
}

fn intraday_files(l: &Layout, sym: &str, minutes: u32) -> Vec<PathBuf> {
    let dir = l.bars.join(format!("tf={minutes}"));
    std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join(format!("{sym}.parquet")))
        .filter(|p| p.is_file())
        .collect()
}

/// Brings `sym` up to now: minutes from the last stored one, at most a month back; daily
/// bars from the last stored one, two years back when there are none.
fn refresh_bars(s: &norsty_core::config::Settings, sym: &str) -> anyhow::Result<Value> {
    let l = layout(s);
    let c = client(s)?;
    let now = crate::wall_now();
    let tomorrow = today().checked_add(1.day())?;
    let month_ago = today().checked_sub(1.month())?;
    let day_of = |t: i64| jiff::Timestamp::from_second(t).map_or(month_ago, ny_day);
    let m_from = last_stored(&l, sym, 1).map_or(month_ago, day_of).max(month_ago);
    let d_from = last_stored(&l, sym, 1440)
        .map_or_else(|| today().checked_sub(2.years()).unwrap_or(month_ago), day_of);
    let minutes = fetch_into(&c, &l, sym, 1, m_from, tomorrow)?;
    // Closed sessions only, into the small recent file: today's bar is still forming (the
    // Terminal builds it from the minutes), and the big file is a download's to rewrite.
    let raw = norsty_ingest::bars::fetch(&c, &[sym.to_owned()], alpaca_tf(1440), d_from, tomorrow)
        .map_err(|e| anyhow!(e.to_string()))?;
    let closed_before = norsty_core::time::ny_midnight(today());
    let fetched = norsty_ingest::write::raw_frame(&raw);
    let times = fetched.i64s("ts");
    let closed = fetched.filter(|i| times[i].is_some_and(|t| t < closed_before));
    let daily = norsty_ingest::write::daily_recent(&l.daily(), &closed)
        .map_err(|e| anyhow!(e.to_string()))?;
    Ok(
        json!({"minutes": minutes, "daily": daily, "from": m_from.to_string(), "at": now.as_second()}),
    )
}

fn bars_json(b: &norsty_core::Bars) -> Value {
    json!({"t": b.t, "o": b.o, "h": b.h, "l": b.l, "c": b.c, "v": b.v})
}

/// The stored daily bars (split-adjusted) and minute bars with the extended sessions.
fn stored_bars(
    s: &norsty_core::config::Settings,
    sym: &str,
    limit: Option<usize>,
) -> anyhow::Result<Value> {
    let store = norsty_data::Store::open(&s.data)?;
    let empty = || norsty_core::Bars::default();
    let d = store
        .bars(
            sym,
            "1d",
            None,
            None,
            Some(2600),
            norsty_data::SessionSel::Rth,
            norsty_data::Adjust::Split,
        )
        .unwrap_or_else(|_| empty());
    let m = store
        .bars(
            sym,
            "1m",
            None,
            None,
            Some(limit.unwrap_or(12_000)),
            norsty_data::SessionSel::Ext,
            norsty_data::Adjust::Split,
        )
        .unwrap_or_else(|_| empty());
    Ok(json!({"symbol": sym, "d": bars_json(&d), "m": bars_json(&m)}))
}

// ── news ──────────────────────────────────────────────────────────────────────────────

fn news_dir(s: &norsty_core::config::Settings, sym: &str) -> PathBuf {
    lab_dir(s).join("news").join(sym)
}

fn news_item(v: &Value) -> Value {
    let t = v["created_at"].as_str().and_then(|x| x.parse::<jiff::Timestamp>().ok());
    json!({
        "id": v["id"], "t": t.map_or(0, |t| t.as_second()),
        "headline": v["headline"], "summary": v["summary"], "source": v["source"],
        "url": v["url"], "symbols": v["symbols"], "author": v["author"],
    })
}

/// News of `sym` in `[start, end)` from Alpaca, stored one file a month.
fn fetch_news(
    s: &norsty_core::config::Settings,
    sym: &str,
    start: Date,
    end: Date,
) -> anyhow::Result<usize> {
    let c = client(s)?;
    let mut items: Vec<Value> = Vec::new();
    c.pages(
        &c.data("/v1beta1/news"),
        &[
            ("symbols", sym.to_string()),
            ("start", utc_iso(ny_midnight(start))),
            ("end", utc_iso(ny_midnight(end).min(crate::wall_now()))),
            ("limit", "50".into()),
            ("sort", "asc".into()),
            ("include_content", "false".into()),
        ],
        |p| items.extend(p["news"].as_array().into_iter().flatten().map(news_item)),
    )
    .map_err(|e| anyhow!(e.to_string()))?;
    let dir = news_dir(s, sym);
    std::fs::create_dir_all(&dir)?;
    let mut by_month: std::collections::BTreeMap<String, Vec<Value>> = Default::default();
    for it in &items {
        by_month.entry(month_of(it["t"].as_i64().unwrap_or(0))).or_default().push(it.clone());
    }
    // Months asked for with no news still get a file, so the span shows as downloaded.
    let mut m = start.first_of_month();
    while m < end {
        by_month.entry(m.strftime("%Y-%m").to_string()).or_default();
        m = m.checked_add(1.month())?;
    }
    for (month, list) in by_month {
        let p = dir.join(format!("{month}.json"));
        let mut old: Vec<Value> = std::fs::read(&p)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        old.retain(|o| !list.iter().any(|n| n["id"] == o["id"]));
        old.extend(list);
        old.sort_by_key(|x| x["t"].as_i64().unwrap_or(0));
        std::fs::write(&p, serde_json::to_vec(&old)?)?;
    }
    Ok(items.len())
}

/// The stored news of `sym`, newest first; the last two weeks are fetched first when the
/// newest stored month is not this one.
fn news(
    s: &norsty_core::config::Settings,
    sym: &str,
    limit: Option<usize>,
    refresh: bool,
) -> anyhow::Result<Value> {
    if norsty_data::demo::is_demo(&s.data) {
        // News is licensed, and news about a real company is never made up.
        return Ok(json!({"symbol": sym, "items": [], "error": "no news in the MVP demo"}));
    }
    let dir = news_dir(s, sym);
    let this = today().strftime("%Y-%m").to_string();
    let fresh = std::fs::metadata(dir.join(format!("{this}.json")))
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 1800))
        && !refresh;
    let mut error = Value::Null;
    if !fresh {
        let from = today().checked_sub(14.days())?;
        if let Err(e) = fetch_news(s, sym, from, today().checked_add(1.day())?) {
            error = json!(e.to_string());
        }
    }
    let mut all: Vec<Value> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read(e.path()).ok())
        .filter_map(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
        .flatten()
        .collect();
    // The bulk download's history (plan P7.8), from the news index when it was synced.
    let seen: std::collections::HashSet<i64> =
        all.iter().filter_map(|x| x["id"].as_i64()).collect();
    all.extend(
        indexed_news(s, sym, limit.unwrap_or(200))
            .into_iter()
            .filter(|x| x["id"].as_i64().is_some_and(|id| !seen.contains(&id))),
    );
    all.sort_by_key(|x| std::cmp::Reverse(x["t"].as_i64().unwrap_or(0)));
    all.truncate(limit.unwrap_or(200));
    Ok(json!({"symbol": sym, "items": all, "error": error}))
}

/// A symbol's newest items in `news_index.db` (`norsty news sync`), as the Terminal reads
/// them; none when the index is missing.
fn indexed_news(s: &norsty_core::config::Settings, sym: &str, limit: usize) -> Vec<Value> {
    let Ok(db) = rusqlite::Connection::open_with_flags(
        s.data.join("news_index.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) else {
        return Vec::new();
    };
    let Ok(mut st) = db.prepare(
        "SELECT i.id, i.available_at, i.headline, coalesce(i.summary, ''), coalesce(i.source, ''),
                coalesce(i.url, ''), i.symbols
         FROM item_symbols x JOIN items i ON i.id = x.id
         WHERE x.symbol = ?1 ORDER BY x.available_at DESC LIMIT ?2",
    ) else {
        return Vec::new();
    };
    st.query_map(rusqlite::params![sym, limit as i64], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?, "t": r.get::<_, i64>(1)?, "headline": r.get::<_, String>(2)?,
            "summary": r.get::<_, String>(3)?, "source": r.get::<_, String>(4)?,
            "url": r.get::<_, String>(5)?,
            "symbols": r.get::<_, String>(6)?.split_whitespace().collect::<Vec<_>>(), "author": "",
        }))
    })
    .map(|rows| rows.flatten().collect())
    .unwrap_or_default()
}

// ── SEC EDGAR ─────────────────────────────────────────────────────────────────────────

fn edgar_dir(s: &norsty_core::config::Settings, sym: &str) -> PathBuf {
    lab_dir(s).join("edgar").join(sym)
}

fn sec_web(s: &norsty_core::config::Settings) -> anyhow::Result<norsty_ingest::web::Web> {
    let ua = s.sec_user_agent.trim();
    if ua.is_empty() || !ua.contains('@') {
        bail!(NO_SEC_UA);
    }
    norsty_ingest::web::Web::new(ua, std::time::Duration::from_millis(150))
        .map_err(|e| anyhow!(e.to_string()))
}

fn age_s(p: &Path) -> Option<u64> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()?.elapsed().ok().map(|e| e.as_secs())
}

fn read_json(p: &Path) -> Option<Value> {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

/// The CIK of a ticker from SEC's list, kept a week.
fn cik_of(
    s: &norsty_core::config::Settings,
    web: &norsty_ingest::web::Web,
    sym: &str,
) -> anyhow::Result<i64> {
    let p = lab_dir(s).join("edgar").join("company_tickers.json");
    if age_s(&p).is_none_or(|a| a > 7 * 86_400) {
        let body = web
            .text("https://www.sec.gov/files/company_tickers.json", &[], &[])
            .map_err(|e| anyhow!(e.to_string()))?;
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&p, body)?;
    }
    let v = read_json(&p).unwrap_or(Value::Null);
    let want = sym.replace('.', "-");
    v.as_object()
        .into_iter()
        .flatten()
        .find(|(_, x)| x["ticker"].as_str().is_some_and(|t| t.eq_ignore_ascii_case(&want)))
        .and_then(|(_, x)| x["cik_str"].as_i64())
        .ok_or_else(|| anyhow!("{sym} has no CIK at SEC (a fund, an ADR or not a US filer)"))
}

/// SEC's submissions of `sym` (the company's profile and its filing list), kept twelve
/// hours.
fn submissions(s: &norsty_core::config::Settings, sym: &str, force: bool) -> anyhow::Result<Value> {
    let p = edgar_dir(s, sym).join("submissions.json");
    if norsty_data::demo::is_demo(&s.data) {
        // The demo carries its SEC data and asks no one (no network, no user agent).
        return read_json(&p).ok_or_else(|| anyhow!("{sym}: no SEC data in the demo"));
    }
    if !force
        && age_s(&p).is_some_and(|a| a < 12 * 3600)
        && let Some(v) = read_json(&p)
    {
        return Ok(v);
    }
    let web = sec_web(s)?;
    let cik = cik_of(s, &web, sym)?;
    let body = web
        .text(&format!("https://data.sec.gov/submissions/CIK{cik:010}.json"), &[], &[])
        .map_err(|e| anyhow!(e.to_string()))?;
    std::fs::create_dir_all(edgar_dir(s, sym))?;
    std::fs::write(&p, &body)?;
    Ok(serde_json::from_str(&body)?)
}

/// The latest periodic report (10-K, 10-Q, 20-F, 40-F) in the submissions: its date.
fn last_report(sub: &Value) -> Option<String> {
    let r = &sub["filings"]["recent"];
    let forms = r["form"].as_array()?;
    let dates = r["filingDate"].as_array()?;
    forms
        .iter()
        .zip(dates)
        .filter(|(f, _)| {
            matches!(f.as_str(), Some("10-K" | "10-Q" | "20-F" | "40-F" | "10-K/A" | "10-Q/A"))
        })
        .filter_map(|(_, d)| d.as_str().map(str::to_string))
        .max()
}

fn company(s: &norsty_core::config::Settings, sym: &str, force: bool) -> anyhow::Result<Value> {
    let sub = submissions(s, sym, force)?;
    let r = &sub["filings"]["recent"];
    let col = |k: &str| r[k].as_array().cloned().unwrap_or_default();
    let (forms, dates, acc, docs, descr) = (
        col("form"),
        col("filingDate"),
        col("accessionNumber"),
        col("primaryDocument"),
        col("primaryDocDescription"),
    );
    let cik = sub["cik"].as_str().and_then(|c| c.parse::<i64>().ok()).unwrap_or(0);
    let filings: Vec<Value> = (0..forms.len().min(40))
        .map(|i| {
            let a = acc[i].as_str().unwrap_or("").replace('-', "");
            json!({
                "form": forms[i], "filed": dates[i], "description": descr.get(i),
                "url": format!("https://www.sec.gov/Archives/edgar/data/{cik}/{a}/{}", docs.get(i).and_then(Value::as_str).unwrap_or("")),
            })
        })
        .collect();
    let addr = &sub["addresses"]["business"];
    Ok(json!({
        "symbol": sym, "name": sub["name"], "cik": cik, "sic": sub["sic"],
        "industry": sub["sicDescription"], "exchanges": sub["exchanges"], "tickers": sub["tickers"],
        "state": sub["stateOfIncorporation"], "fiscal_year_end": sub["fiscalYearEnd"],
        "website": sub["website"], "phone": sub["phone"], "category": sub["category"],
        "address": format!("{}, {}, {} {}", addr["street1"].as_str().unwrap_or(""), addr["city"].as_str().unwrap_or(""), addr["stateOrCountry"].as_str().unwrap_or(""), addr["zipCode"].as_str().unwrap_or("")),
        "last_report": last_report(&sub), "filings": filings,
        "fetched": age_s(&edgar_dir(s, sym).join("submissions.json")),
    }))
}

/// Copies the SEC data of the demo's stocks into the demo store at `dir`, fetched (or read
/// from the cache) with this store's settings and cut to what the Company window reads:
/// the profile and the latest sixty filings. SEC data is public domain.
fn demo_sec(s: &norsty_core::config::Settings, dir: &str) -> anyhow::Result<Value> {
    let dir = std::path::PathBuf::from(dir);
    anyhow::ensure!(norsty_data::demo::is_demo(&dir), "{} is no demo store", dir.display());
    anyhow::ensure!(!norsty_data::demo::is_demo(&s.data), "fetch with a real store's settings");
    let mut done = Vec::new();
    for sym in norsty_data::demo::stocks() {
        let mut sub = submissions(s, sym, false)?;
        if let Some(recent) = sub["filings"]["recent"].as_object_mut() {
            for col in recent.values_mut() {
                if let Some(a) = col.as_array_mut() {
                    a.truncate(60);
                }
            }
        }
        if let Some(filings) = sub["filings"].as_object_mut() {
            filings.remove("files");
        }
        let out = dir.join("lab").join("edgar").join(sym);
        std::fs::create_dir_all(&out)?;
        std::fs::write(out.join("submissions.json"), serde_json::to_vec(&sub)?)?;
        done.push(sym);
    }
    Ok(json!({"dir": dir, "companies": done.len()}))
}

// ── assets (search) ───────────────────────────────────────────────────────────────────

/// Tradable US equities matching `q` by symbol or name, from Alpaca's list kept a day.
fn assets(s: &norsty_core::config::Settings, q: &str, limit: usize) -> anyhow::Result<Value> {
    let p = lab_dir(s).join("assets.json");
    if norsty_data::demo::is_demo(&s.data) {
        // The demo's own names, never Alpaca's list.
        let f = pq::read(
            &s.data.join("meta/assets.parquet"),
            Some(&["symbol", "name", "exchange"]),
            &[],
        )?;
        let (sym, name, ex) = (f.strs("symbol"), f.strs("name"), f.strs("exchange"));
        let slim: Vec<Value> =
            (0..f.len()).map(|i| json!({"s": sym[i], "name": name[i], "ex": ex[i]})).collect();
        std::fs::create_dir_all(lab_dir(s))?;
        std::fs::write(&p, serde_json::to_vec(&slim)?)?;
    } else if age_s(&p).is_none_or(|a| a > 86_400) {
        let list = crate::account::paper_get(s, "/v2/assets?status=active&asset_class=us_equity")?;
        let slim: Vec<Value> = list
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["tradable"] == true)
            .map(|a| json!({"s": a["symbol"], "name": a["name"], "ex": a["exchange"]}))
            .collect();
        std::fs::create_dir_all(lab_dir(s))?;
        std::fs::write(&p, serde_json::to_vec(&slim)?)?;
    }
    let all: Vec<Value> = read_json(&p).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let q = q.trim().to_uppercase();
    let mut hits: Vec<(u8, &Value)> = all
        .iter()
        .filter_map(|a| {
            let sym = a["s"].as_str()?;
            let name = a["name"].as_str().unwrap_or("").to_uppercase();
            let rank = if sym == q {
                0
            } else if sym.starts_with(&q) {
                1
            } else if name.contains(&q) {
                2
            } else {
                return None;
            };
            Some((rank, a))
        })
        .collect();
    hits.sort_by_key(|(r, a)| (*r, a["s"].as_str().map_or(0, str::len)));
    Ok(
        json!({"q": q, "items": hits.into_iter().take(limit).map(|(_, a)| a.clone()).collect::<Vec<_>>()}),
    )
}

// ── inventory and removal ─────────────────────────────────────────────────────────────

/// Months of the `ts` column of a bar file, and its row count.
fn months_in(p: &Path) -> (std::collections::BTreeSet<String>, usize) {
    let Ok(f) = pq::read(p, Some(&["ts"]), &[]) else { return Default::default() };
    let ts = f.ints("ts");
    (ts.iter().flatten().map(|t| month_of(*t)).collect(), f.len())
}

/// The stored sets. With a symbol: its sets with their exact months (the bar files'
/// times are read). Without: every symbol's intraday sets by year and size only (no file
/// is opened, the store holds thousands), and the shared daily file as one set.
fn list(s: &norsty_core::config::Settings, only: Option<&str>) -> Value {
    let l = layout(s);
    let mut sets: Vec<Value> = Vec::new();
    type Acc = (std::collections::BTreeSet<String>, u64, usize);
    for (minutes, tf) in [(1u32, "1m"), (5, "5m"), (15, "15m"), (60, "1h")] {
        let dir = l.bars.join(format!("tf={minutes}"));
        let mut by_sym: std::collections::BTreeMap<String, Acc> = Default::default();
        for year in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let y = year.file_name().to_string_lossy().trim_start_matches("year=").to_string();
            let files: Vec<PathBuf> = match only {
                Some(sym) => vec![year.path().join(format!("{sym}.parquet"))],
                None => std::fs::read_dir(year.path())
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .collect(),
            };
            for p in files {
                if !p.is_file() || p.extension().is_none_or(|e| e != "parquet") {
                    continue;
                }
                let Some(sym) = p.file_stem().and_then(|x| x.to_str()).map(str::to_string) else {
                    continue;
                };
                let e = by_sym.entry(sym).or_default();
                if only.is_some() {
                    let (months, rows) = months_in(&p);
                    e.0.extend(months);
                    e.2 += rows;
                } else {
                    e.0.insert(y.clone());
                }
                e.1 += file_bytes(&p);
            }
        }
        for (sym, (spans, bytes, rows)) in by_sym {
            let key = if only.is_some() { "months" } else { "years" };
            sets.push(json!({"kind": "bars", "symbol": sym, "tf": tf, key: spans, "bytes": bytes, "rows": rows}));
        }
    }
    if l.daily().is_file() {
        let total: u64 = norsty_data::daily::files(&l.daily()).iter().map(|p| file_bytes(p)).sum();
        match only {
            Some(sym) => {
                let all_rows: usize =
                    norsty_data::daily::files(&l.daily()).iter().filter_map(|p| pq::row_count(p).ok()).sum();
                let mine_only = [pq::Prune::StrIn("symbol".into(), vec![sym.to_owned()])];
                if let Ok(f) = norsty_data::daily::read(&l.daily(), Some(&["symbol", "ts"]), &mine_only) {
                    let (syms, ts) = (f.strs("symbol"), f.ints("ts"));
                    let mine: Vec<i64> =
                        (0..f.len()).filter(|&i| syms[i].as_deref() == Some(sym)).filter_map(|i| ts[i]).collect();
                    if !mine.is_empty() {
                        let months: std::collections::BTreeSet<String> = mine.iter().map(|t| month_of(*t)).collect();
                        let bytes = (total as f64 * mine.len() as f64 / all_rows.max(1) as f64) as u64;
                        sets.push(json!({"kind": "bars", "symbol": sym, "tf": "1d", "months": months, "bytes": bytes, "rows": mine.len(), "shared_file": true}));
                    }
                }
            }
            None => sets.push(json!({"kind": "bars", "symbol": "*", "tf": "1d", "years": [], "bytes": total, "shared_file": true})),
        }
    }
    let lab = lab_dir(s);
    for kind in ["news", "edgar"] {
        for d in std::fs::read_dir(lab.join(kind)).into_iter().flatten().flatten() {
            let p = d.path();
            let sym = d.file_name().to_string_lossy().to_string();
            if !p.is_dir() || only.is_some_and(|o| o != sym) {
                continue;
            }
            let files: Vec<String> = std::fs::read_dir(&p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().trim_end_matches(".json").to_string())
                .collect();
            let (kind_out, months): (&str, Vec<String>) = match kind {
                "news" => ("news", files),
                _ => ("company", files),
            };
            sets.push(json!({"kind": kind_out, "symbol": sym, "tf": "", "months": months, "bytes": dir_bytes(&p)}));
        }
    }
    let total: u64 = sets.iter().filter_map(|x| x["bytes"].as_u64()).sum();
    json!({"sets": sets, "bytes": total, "root": s.data, "symbol": only})
}

/// Keeps the rows of a bar file outside `[a, b)` (seconds); removes the file when none stay.
fn cut_file(p: &Path, a: i64, b: i64, symbol: Option<&str>) -> anyhow::Result<usize> {
    let f = pq::read(p, None, &[])?;
    let ts = f.ints("ts");
    let syms = symbol.map(|_| f.strs("symbol"));
    let gone = |i: usize| {
        let in_span = ts[i].is_some_and(|t| t >= a && t < b);
        let mine = match (&syms, symbol) {
            (Some(ss), Some(want)) => ss[i].as_deref() == Some(want),
            _ => true,
        };
        in_span && mine
    };
    let kept = f.filter(|i| !gone(i));
    let removed = f.len() - kept.len();
    if removed == 0 {
        return Ok(0);
    }
    if kept.is_empty() {
        std::fs::remove_file(p)?;
    } else {
        pq::write(p, &kept, pq::WriteOpts { v2: symbol.is_none() })?;
    }
    Ok(removed)
}

fn rm(
    s: &norsty_core::config::Settings,
    kind: &str,
    sym: &str,
    tf: &str,
    from: Option<&str>,
    to: Option<&str>,
) -> anyhow::Result<Value> {
    let whole = from.is_none() && to.is_none();
    let (a, b) = if whole {
        (i64::MIN, i64::MAX)
    } else {
        let start = from.map(month_start).transpose()?.unwrap_or(Date::constant(1990, 1, 1));
        let end = match to {
            None | Some("now") => today().checked_add(1.day())?,
            Some(t) => month_start(t)?.checked_add(1.month())?,
        };
        (ny_midnight(start).as_second(), ny_midnight(end).as_second())
    };
    let l = layout(s);
    let mut removed = 0usize;
    match kind {
        "bars" => {
            let minutes = tf_minutes(tf)?;
            if minutes == 1440 {
                let guard = norsty_ingest::write::daily_lock(&l.daily())
                    .map_err(|e| anyhow!(e.to_string()))?;
                for p in norsty_data::daily::files(&l.daily()) {
                    removed += cut_file(&p, a, b, Some(sym))?;
                }
                drop(guard);
            } else {
                for p in intraday_files(&l, sym, minutes) {
                    removed += if whole {
                        let n = pq::row_count(&p).unwrap_or(0);
                        std::fs::remove_file(&p)?;
                        n
                    } else {
                        cut_file(&p, a, b, None)?
                    };
                }
            }
        }
        "news" => {
            let dir = lab_dir(s).join(kind).join(sym);
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let month = name.get(..7).unwrap_or("");
                let t = month_start(month).map_or(0, |d| ny_midnight(d).as_second());
                if whole || (t >= a && t < b) {
                    std::fs::remove_file(e.path())?;
                    removed += 1;
                }
            }
            if std::fs::read_dir(&dir).is_ok_and(|mut d| d.next().is_none()) {
                std::fs::remove_dir(&dir)?;
            }
        }
        "company" | "edgar" => {
            let dir = edgar_dir(s, sym);
            if dir.is_dir() {
                removed = std::fs::read_dir(&dir)?.count();
                std::fs::remove_dir_all(&dir)?;
            }
        }
        _ => bail!("norsty data rm bars|news|company SYMBOL"),
    }
    Ok(json!({"ok": true, "kind": kind, "symbol": sym, "tf": tf, "removed": removed}))
}

/// The box ladder of a symbol: its daily close chart at each box of
/// `LADDER_BOXES`, every column as `[kind, first bar, last bar, boxes, mark]`, with the
/// bars' times so the rows line up in time.
fn box_ladder(
    s: &norsty_core::config::Settings,
    sym: &str,
    from: Option<&str>,
) -> anyhow::Result<Value> {
    let store = norsty_data::Store::open(&s.data)?;
    let bars = store.bars(
        sym,
        "1d",
        from,
        None,
        None,
        norsty_data::SessionSel::Rth,
        norsty_data::Adjust::Split,
    )?;
    anyhow::ensure!(!bars.c.is_empty(), "no daily bars of {sym} in the store");
    let rows = norsty_pnf::sequence::box_ladder(&bars.c, &norsty_pnf::sequence::LADDER_BOXES, 3)?;
    let rows: Vec<Value> = rows
        .iter()
        .map(|(b, g)| {
            let cols: Vec<Value> = g
                .tokens
                .iter()
                .map(|t| {
                    let x = matches!(t.kind, norsty_pnf::Kind::X);
                    json!([if x { "X" } else { "O" }, t.i0, t.i1, t.len, t.text()])
                })
                .collect();
            json!({ "box": b, "text": g.text(), "columns": cols })
        })
        .collect();
    Ok(json!({ "symbol": sym, "t": bars.t, "c": bars.c, "rows": rows }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_of_months() {
        let (a, b) = span(Some("2025-01"), Some("2025-03")).unwrap();
        assert_eq!(a.to_string(), "2025-01-01");
        assert_eq!(b.to_string(), "2025-04-01");
        assert!(span(Some("2025-05"), Some("2025-03")).is_err());
        assert!(month_start("2025").is_err());
    }

    #[test]
    fn timeframes() {
        assert_eq!(tf_minutes("1h").unwrap(), 60);
        assert!(tf_minutes("2h").is_err());
        assert_eq!(alpaca_tf(15), "15Min");
    }
}

#[cfg(test)]
mod demo_guard {
    use super::*;

    #[test]
    fn a_demo_store_takes_no_downloads() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("meta")).unwrap();
        std::fs::write(dir.path().join("meta/demo.json"), "{}").unwrap();
        let mut settings = norsty_core::config::Settings::load();
        settings.data = dir.path().to_path_buf();
        let error = super::client(&settings).unwrap_err();
        assert!(error.to_string().contains("synthetic demo store"), "{error}");
    }

    #[test]
    fn a_span_cuts_at_months_or_years() {
        let day = |y, m, d| Date::new(y, m, d).unwrap();
        let months = pieces(day(2024, 11, 1), day(2025, 2, 10), false).unwrap();
        assert_eq!(
            months,
            vec![
                (day(2024, 11, 1), day(2024, 12, 1)),
                (day(2024, 12, 1), day(2025, 1, 1)),
                (day(2025, 1, 1), day(2025, 2, 1)),
                (day(2025, 2, 1), day(2025, 2, 10)),
            ]
        );
        let years = pieces(day(2023, 3, 1), day(2025, 2, 10), true).unwrap();
        assert_eq!(years.len(), 3);
        assert_eq!(years[0], (day(2023, 3, 1), day(2024, 1, 1)));
        assert!(pieces(day(2025, 1, 1), day(2025, 1, 1), false).unwrap().is_empty());
    }

    struct Cancelled;

    impl Progress for Cancelled {
        fn step(&self, _done: usize, _total: usize, _piece: &str) {}

        fn cancelled(&self) -> bool {
            true
        }
    }

    #[test]
    fn a_cancelled_download_fetches_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = norsty_core::config::Settings::load();
        settings.data = dir.path().to_path_buf();
        let api = Api::new(settings);
        let error = api
            .download_with(Kind::Bars, "AAPL", "1d", Some("2024-01"), Some("2024-03"), &Cancelled)
            .unwrap_err();
        let typed = error.downcast_ref::<norsty_proto::Error>().unwrap();
        assert_eq!(typed.kind, norsty_proto::ErrorKind::Cancelled);
        assert!(typed.message.contains("after 0 of 1"), "{typed}");
    }
}
