//! The calendar, the asset list and the universe.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use crate::IngestError;
use crate::client::DataClient;
use crate::layout::Layout;
use crate::write::{flag, strings, write};
use norsty_data::pq::{self, Col, Frame, parse_date};

const EXCHANGES: [&str; 5] = ["NYSE", "NASDAQ", "AMEX", "ARCA", "BATS"];
static NONCOMMON: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(warrants?|units?|rights?|preferred|depositary shares|notes due|debentures)\b",
    )
    .expect("re")
});

/// A ticker the data API accepts: inactive assets also carry CUSIP-like codes and
/// `_DELISTED` names, which it answers with 400 and which fail a whole batch.
static TICKER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Z][A-Z0-9]{0,5}(\.[A-Z]{1,2})?$").expect("re"));

// Universe rules (plan P7.1b): the top common stocks by median dollar volume over the last
// year of sessions, with at least a year of them, plus the context ETFs.
const UNIVERSE_MIN_DV: f64 = 2_000_000.0;
const UNIVERSE_MIN_PRICE: f64 = 1.0;
const UNIVERSE_DAYS: i64 = 252;
const UNIVERSE_TOP: usize = 1000;
/// The benchmarks and the sector SPDRs, always in the universe (breadth and comparison).
const CONTEXT: [&str; 14] = [
    "SPY", "QQQ", "IWM", "XLB", "XLC", "XLE", "XLF", "XLI", "XLK", "XLP", "XLRE", "XLU", "XLV",
    "XLY",
];

fn hhmm(v: &str) -> String {
    let v = v.replace(':', "");
    format!("{}:{}", v.get(..2).unwrap_or("00"), v.get(2..4).unwrap_or("00"))
}

pub fn refresh_calendar(client: &DataClient, layout: &Layout) -> Result<usize, IngestError> {
    let end = format!(
        "{}-12-31",
        jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::UTC).year() + 1
    );
    let days = client
        .bars_source()
        .calendar(client, "2015-12-01", &end)
        .map_err(crate::client::from_fetch)?;
    let mut cols: [Vec<Option<String>>; 5] = Default::default();
    for r in &days {
        let s = |v: &str, d: &str| hhmm(if v.is_empty() { d } else { v });
        cols[0].push(Some(r.date.clone()));
        cols[1].push(Some(s(&r.open, "0930")));
        cols[2].push(Some(s(&r.close, "1600")));
        cols[3].push(Some(s(&r.session_open, "0400")));
        cols[4].push(Some(s(&r.session_close, "2000")));
    }
    let n = cols[0].len();
    let [a, b, c, d, e] = cols;
    let f = Frame::new()
        .with("date", Col::Str(a))
        .with("open", Col::Str(b))
        .with("close", Col::Str(c))
        .with("session_open", Col::Str(d))
        .with("session_close", Col::Str(e));
    write(&layout.meta_file("calendar"), &f, false)?;
    Ok(n)
}

/// Active and inactive US equities. Flags derived before (ETF, non-common) are kept; the
/// day a symbol is first seen inactive is recorded, so delistings have a date.
pub fn refresh_assets(client: &DataClient, layout: &Layout) -> Result<usize, IngestError> {
    let path = layout.meta_file("assets");
    // The previous rows, by symbol.
    let mut prev: HashMap<String, Vec<Option<String>>> = HashMap::new();
    let cols = [
        "symbol",
        "name",
        "exchange",
        "tradable",
        "fractionable",
        "shortable",
        "easy_to_borrow",
        "marginable",
        "is_etf",
        "noncommon",
        "status",
        "has_options",
        "first_seen",
        "inactive_since",
    ];
    if path.exists() {
        let f = pq::read(&path, None, &[])?;
        let by: Vec<Vec<Option<String>>> = cols.iter().map(|c| f.strs(c)).collect();
        for i in 0..f.len() {
            let r: Vec<Option<String>> = by.iter().map(|c| c[i].clone()).collect();
            if let Some(Some(s)) = r.first() {
                prev.insert(s.clone(), r);
            }
        }
    }
    let get = |sym: &str, k: &str| -> Option<String> {
        prev.get(sym).and_then(|r| r[cols.iter().position(|c| *c == k).unwrap_or(0)].clone())
    };
    let today = crate::layout::ny_day(jiff::Timestamp::now()).to_string();
    let mut seen = std::collections::HashSet::new();
    // One row per asset, in the columns of `cols`.
    let mut rows: Vec<Asset> = Vec::new();
    {
        for status in ["active", "inactive"] {
            let list = client
                .bars_source()
                .assets(client, status == "active")
                .map_err(crate::client::from_fetch)?;
            for a in &list {
                // The source's row in the shape this reader takes (plan 6.11).
                let r = serde_json::json!({
                    "symbol": a.symbol, "name": a.name, "exchange": a.exchange,
                    "tradable": a.tradable, "fractionable": a.fractionable, "shortable": a.shortable,
                    "easy_to_borrow": a.easy_to_borrow, "marginable": a.marginable,
                    "attributes": if a.has_options { vec!["has_options"] } else { vec![] },
                });
                let sym = r["symbol"].as_str().unwrap_or("").to_string();
                if seen.contains(&sym) || !EXCHANGES.contains(&r["exchange"].as_str().unwrap_or(""))
                {
                    continue;
                }
                seen.insert(sym.clone());
                let name = r["name"].as_str().unwrap_or("").to_string();
                let mut inactive_since = get(&sym, "inactive_since");
                if status == "inactive" && inactive_since.is_none() {
                    inactive_since =
                        (get(&sym, "status").as_deref() == Some("active")).then(|| today.clone());
                }
                if status == "active" {
                    inactive_since = None;
                }
                let b = |k: &str| r[k].as_bool().unwrap_or(false);
                let is_etf = get(&sym, "is_etf").is_some_and(|v| v == "true");
                let noncommon = get(&sym, "noncommon").map_or_else(
                    || NONCOMMON.is_match(&name) || sym.contains('.'),
                    |v| v == "true",
                );
                let has_options = r["attributes"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x == "has_options"));
                let first_seen = get(&sym, "first_seen").unwrap_or_else(|| today.clone());
                rows.push(Asset {
                    symbol: sym,
                    name: Some(name),
                    exchange: r["exchange"].as_str().map(String::from),
                    flags: [
                        Some(b("tradable")),
                        Some(b("fractionable")),
                        Some(b("shortable")),
                        Some(b("easy_to_borrow")),
                        Some(b("marginable")),
                        Some(is_etf),
                        Some(noncommon),
                    ],
                    status: status.to_string(),
                    has_options,
                    first_seen: Some(first_seen),
                    inactive_since,
                });
            }
        }
        // Symbols that vanished from both lists stay, marked inactive.
        for (sym, r) in &prev {
            if seen.contains(sym) {
                continue;
            }
            let v = |k: &str| r[cols.iter().position(|c| *c == k).unwrap_or(0)].clone();
            let bo = |k: &str| v(k).map(|x| x == "true");
            rows.push(Asset {
                symbol: sym.clone(),
                name: v("name"),
                exchange: v("exchange"),
                flags: [
                    bo("tradable"),
                    bo("fractionable"),
                    bo("shortable"),
                    bo("easy_to_borrow"),
                    bo("marginable"),
                    bo("is_etf"),
                    bo("noncommon"),
                ],
                status: "inactive".into(),
                has_options: bo("has_options").unwrap_or(false),
                first_seen: Some(v("first_seen").unwrap_or_else(|| today.clone())),
                inactive_since: Some(v("inactive_since").unwrap_or_else(|| today.clone())),
            });
        }
    }
    let flag_col = |k: usize| Col::Bool(rows.iter().map(|r| r.flags[k]).collect());
    let f = Frame::new()
        .with("symbol", Col::Str(rows.iter().map(|r| Some(r.symbol.clone())).collect()))
        .with("name", Col::Str(rows.iter().map(|r| r.name.clone()).collect()))
        .with("exchange", Col::Str(rows.iter().map(|r| r.exchange.clone()).collect()))
        .with("tradable", flag_col(0))
        .with("fractionable", flag_col(1))
        .with("shortable", flag_col(2))
        .with("easy_to_borrow", flag_col(3))
        .with("marginable", flag_col(4))
        .with("is_etf", flag_col(5))
        .with("noncommon", flag_col(6))
        .with("status", Col::Str(rows.iter().map(|r| Some(r.status.clone())).collect()))
        .with("has_options", Col::Bool(rows.iter().map(|r| Some(r.has_options)).collect()))
        .with(
            "first_seen",
            Col::Date(rows.iter().map(|r| r.first_seen.as_deref().and_then(parse_date)).collect()),
        )
        .with(
            "inactive_since",
            Col::Date(
                rows.iter().map(|r| r.inactive_since.as_deref().and_then(parse_date)).collect(),
            ),
        );
    write(&path, &f, false)
}

/// One row of `meta/assets.parquet`.
struct Asset {
    symbol: String,
    name: Option<String>,
    exchange: Option<String>,
    /// tradable, fractionable, shortable, easy_to_borrow, marginable, is_etf, noncommon.
    flags: [Option<bool>; 7],
    status: String,
    has_options: bool,
    first_seen: Option<String>,
    inactive_since: Option<String>,
}

/// Liquid common stocks plus the context ETFs, from the raw daily bars. This list only
/// decides what gets downloaded; strategies filter by liquidity as of each bar's date.
pub fn recompute_universe(layout: &Layout) -> Result<usize, IngestError> {
    let path = layout.meta_file("universe");
    let mut context: std::collections::HashSet<String> =
        strings(&path, &["symbol", "context"], |f, i| flag(f, "context", i))?.into_iter().collect();
    context.extend(CONTEXT.iter().map(|s| (*s).to_string()));
    // The last UNIVERSE_DAYS bars of each symbol (ts, c, h, l, v) and its first bar.
    #[derive(Default)]
    struct Last {
        rows: std::collections::VecDeque<(i64, Option<f64>, Option<f64>, Option<f64>, Option<f64>)>,
        first: i64,
    }
    let keep = usize::try_from(UNIVERSE_DAYS).unwrap_or(252);
    let mut by: HashMap<String, Last> = HashMap::new();
    norsty_data::daily::scan(
        &layout.daily(),
        Some(&["symbol", "ts", "c", "h", "l", "v"]),
        &[],
        |f| {
            let (s, ts) = (f.strs("symbol"), f.i64s("ts"));
            let (c, h, l, v) = (f.f64s("c"), f.f64s("h"), f.f64s("l"), f.f64s("v"));
            for i in 0..f.len() {
                let (Some(s), Some(t)) = (&s[i], ts[i]) else { continue };
                let e = by.entry(s.clone()).or_insert_with(|| Last { first: t, ..Last::default() });
                e.first = e.first.min(t);
                let row = (t, c[i], h[i], l[i], v[i]);
                let at = e.rows.partition_point(|r| r.0 <= t);
                e.rows.insert(at, row);
                if e.rows.len() > keep {
                    e.rows.pop_front();
                }
            }
            Ok(())
        },
    )?;
    let assets = pq::read(&layout.meta_file("assets"), None, &[])?;
    let a_sym = assets.strs("symbol");
    let (a_name, a_ex, a_status) =
        (assets.strs("name"), assets.strs("exchange"), assets.strs("status"));
    let bools = |name: &str| -> Vec<Option<bool>> {
        match assets.col(name) {
            Some(Col::Bool(v)) => v.clone(),
            _ => vec![None; assets.len()],
        }
    };
    let (a_tradable, a_etf, a_nonc) = (bools("tradable"), bools("is_etf"), bools("noncommon"));
    struct U {
        symbol: String,
        med_dv: Option<f64>,
        med_price: Option<f64>,
        last_price: Option<f64>,
        ndays: i64,
        med_range: Option<f64>,
        first_ts: i64,
        name: Option<String>,
        exchange: Option<String>,
        is_etf: Option<bool>,
        noncommon: Option<bool>,
        context: bool,
    }
    let mut out: Vec<U> = Vec::new();
    for i in 0..assets.len() {
        let Some(sym) = &a_sym[i] else { continue };
        let Some(last) = by.get(sym) else { continue };
        let ctx = context.contains(sym);
        let med = |f: &dyn Fn(
            &(i64, Option<f64>, Option<f64>, Option<f64>, Option<f64>),
        ) -> Option<f64>| {
            let mut v: Vec<f64> = last.rows.iter().filter_map(f).filter(|x| !x.is_nan()).collect();
            pq::median(&mut v)
        };
        let med_dv = med(&|r| Some(r.1? * r.4?));
        let med_price = med(&|r| r.1);
        let med_range = med(&|r| {
            let c = r.1.filter(|c| *c != 0.0)?;
            Some((r.2? - r.3?) / c)
        });
        let last_price = last.rows.back().and_then(|r| r.1);
        let ndays = last.rows.len() as i64;
        let ok = a_status[i].as_deref() == Some("active")
            && a_tradable[i] == Some(true)
            && (ctx
                || (a_nonc[i] == Some(false)
                    && ndays >= UNIVERSE_DAYS
                    && med_dv.is_some_and(|x| x >= UNIVERSE_MIN_DV)
                    && med_price.is_some_and(|x| x >= UNIVERSE_MIN_PRICE)));
        if ok {
            out.push(U {
                symbol: sym.clone(),
                med_dv,
                med_price,
                last_price,
                ndays,
                med_range,
                first_ts: last.first,
                name: a_name[i].clone(),
                exchange: a_ex[i].clone(),
                is_etf: a_etf[i],
                noncommon: a_nonc[i],
                context: ctx,
            });
        }
    }
    out.sort_by(|a, b| match (a.med_dv, b.med_dv) {
        (Some(x), Some(y)) => y.partial_cmp(&x).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    // Most traded first: keep the first UNIVERSE_TOP stocks and every context symbol.
    let mut stocks = 0;
    out.retain(|u| {
        if u.context {
            return true;
        }
        stocks += 1;
        stocks <= UNIVERSE_TOP
    });
    let f = Frame::new()
        .with("symbol", Col::Str(out.iter().map(|u| Some(u.symbol.clone())).collect()))
        .with("med_dv", Col::F64(out.iter().map(|u| u.med_dv).collect()))
        .with("med_price", Col::F64(out.iter().map(|u| u.med_price).collect()))
        .with("last_price", Col::F64(out.iter().map(|u| u.last_price).collect()))
        .with("ndays", Col::I64(out.iter().map(|u| Some(u.ndays)).collect()))
        .with("med_range", Col::F64(out.iter().map(|u| u.med_range).collect()))
        .with("first_ts", Col::Ts(out.iter().map(|u| Some(u.first_ts)).collect()))
        .with("name", Col::Str(out.iter().map(|u| u.name.clone()).collect()))
        .with("exchange", Col::Str(out.iter().map(|u| u.exchange.clone()).collect()))
        .with("is_etf", Col::Bool(out.iter().map(|u| u.is_etf).collect()))
        .with("noncommon", Col::Bool(out.iter().map(|u| u.noncommon).collect()))
        .with("context", Col::Bool(out.iter().map(|u| Some(u.context)).collect()));
    write(&path, &f, false)
}

/// Symbols by liquidity, most traded first (the file is written in that order).
pub fn universe(layout: &Layout) -> Result<Vec<String>, IngestError> {
    let p = layout.meta_file("universe");
    if !p.exists() {
        return Err(IngestError::Other(format!("{} is missing", p.display())));
    }
    let f = pq::read(&p, Some(&["symbol", "med_dv"]), &[])?;
    let mut rows: Vec<(Option<f64>, String)> = f
        .f64s("med_dv")
        .into_iter()
        .zip(f.strs("symbol"))
        .filter_map(|(d, s)| Some((d, s?)))
        .collect();
    rows.sort_by(|a, b| match (a.0, b.0) {
        (Some(x), Some(y)) => y.partial_cmp(&x).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    Ok(rows.into_iter().map(|r| r.1).collect())
}

/// Common stocks that left the exchange (inactive at Alpaca): their history is downloaded
/// once, so a backtest over the past sees the stocks that later went away too.
pub fn delisted(layout: &Layout) -> Result<Vec<String>, IngestError> {
    let p = layout.meta_file("assets");
    if !p.exists() {
        return Ok(Vec::new());
    }
    let f = pq::read(&p, Some(&["symbol", "status", "noncommon", "is_etf", "exchange"]), &[])?;
    let (s, st, ex) = (f.strs("symbol"), f.strs("status"), f.strs("exchange"));
    let mut v: Vec<String> = (0..f.len())
        .filter(|&i| {
            st[i].as_deref() == Some("inactive")
                && !flag(&f, "noncommon", i)
                && !flag(&f, "is_etf", i)
                && ex[i].as_deref().is_some_and(|e| EXCHANGES.contains(&e))
        })
        .filter_map(|i| s[i].clone())
        .filter(|sym| TICKER.is_match(sym))
        .collect();
    v.sort();
    Ok(v)
}
