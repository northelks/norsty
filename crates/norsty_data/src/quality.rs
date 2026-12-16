//! The data quality monitor (`norsty data doctor`).
//!
//! Checks in code over the stored daily bars, splits and news, over the last `days`
//! trading days of the calendar:
//! - **missing days**: a trading day with no bars at all, or a regular symbol (bars on at
//!   least 90 % of the days) without a bar on a day;
//! - **bad bars**: non-positive prices, high below low, a close outside the bar's range;
//! - **unrecorded splits**: an overnight jump within 2 % of a split ratio with no split in
//!   the corporate actions within three days (stocks above $1);
//! - **outliers**: a daily move above 50 % and above 12 robust sigmas (above $5);
//! - **zero volume**: a daily bar of a regular symbol with no volume (a stale print);
//! - **empty news days**: a trading day with no stored news at all;
//! - **lag**: the newest daily bar or news item behind the last closed trading day.
//!
//! The result goes to `data/meta/quality.json`; the Terminal's Data place reads it.

use jiff::civil::Date;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path as FsPath, PathBuf};

const RATIOS: &[f64] =
    &[2.0, 3.0, 4.0, 5.0, 8.0, 10.0, 20.0, 0.5, 1.0 / 3.0, 0.25, 0.2, 0.125, 0.1, 0.05, 0.02];
const MAX_PER_KIND: usize = 100;

fn issue(kind: &str, level: &str, detail: String, symbol: &str, day: &str) -> Value {
    json!({"kind": kind, "level": level, "symbol": symbol, "date": day, "detail": detail})
}

pub fn path(data: &FsPath) -> PathBuf {
    data.join("meta").join("quality.json")
}

pub fn load(data: &FsPath) -> Value {
    std::fs::read(path(data))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| json!({}))
}

pub fn save(report: &Value, data: &FsPath) {
    let p = path(data);
    let tmp = p.with_extension("tmp");
    let saved = std::fs::create_dir_all(p.parent().unwrap_or(data))
        .and_then(|()| std::fs::write(&tmp, serde_json::to_vec_pretty(report)?))
        .and_then(|()| std::fs::rename(&tmp, &p));
    if let Err(e) = saved {
        tracing::warn!(target: "norsty::data", error = %e, path = %p.display(), "the quality report was not saved");
    }
}

/// One line for the tray and the review.
pub fn headline(report: &Value) -> String {
    let Some(o) = report.as_object() else { return String::new() };
    if o.is_empty() {
        return String::new();
    }
    if report["status"] == "ok" {
        return "Data checks pass".into();
    }
    let parts: Vec<String> = report["counts"]
        .as_object()
        .map(|c| {
            c.iter()
                .map(|(k, n)| {
                    let n = n.as_i64().unwrap_or(0);
                    format!("{n} {}{}", k.replace('_', " "), if n == 1 { "" } else { "s" })
                })
                .collect()
        })
        .unwrap_or_default();
    format!("Data: {}", parts.join(", "))
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

type Bar = (String, f64, f64, f64, f64, f64);

fn symbol_checks(sym: &str, bars: &[Bar], span: &[String], splits: &[Date]) -> Vec<Value> {
    let mut out = Vec::new();
    let have: std::collections::HashSet<&str> = bars.iter().map(|b| b.0.as_str()).collect();
    let inside: Vec<&String> = span.iter().filter(|d| **d >= bars[0].0).collect();
    let got = inside.iter().filter(|d| have.contains(d.as_str())).count();
    if inside.len() >= 20 && got as f64 >= 0.9 * inside.len() as f64 {
        let last = &bars[bars.len() - 1].0;
        for d in &inside {
            if !have.contains(d.as_str()) && *d <= last {
                out.push(issue("missing_bar", "warn", "no daily bar".into(), sym, d));
            }
        }
    }
    for (d, _, _, _, _, v) in bars {
        if *v <= 0.0 && span.first().is_some_and(|s| d >= s) {
            out.push(issue("zero_volume", "warn", "a daily bar with no volume".into(), sym, d));
        }
    }
    let mut rets = Vec::new();
    for w in bars.windows(2) {
        let c0 = w[0].4;
        let (d, o, h, lo, c, _) = &w[1];
        if o.min(*h).min(*lo).min(*c) <= 0.0 || h < lo || !(lo - 1e-9 <= *c && *c <= h + 1e-9) {
            out.push(issue("bad_bar", "error", format!("o {o} h {h} l {lo} c {c}"), sym, d));
            continue;
        }
        if c0 > 0.0 {
            rets.push((c / c0).ln());
        }
    }
    if rets.len() < 20 {
        return out;
    }
    let med = median(&mut rets.clone());
    let mut dev: Vec<f64> = rets.iter().map(|r| (r - med).abs()).collect();
    let mad = {
        let m = median(&mut dev);
        if m == 0.0 { 1e-4 } else { m }
    };
    for w in bars.windows(2) {
        let c0 = w[0].4;
        let (d, o, _, _, c, _) = &w[1];
        if c0 <= 0.0 || *o <= 0.0 || *c <= 0.0 || span.first().is_none_or(|s| d < s) {
            continue;
        }
        let gap = o / c0;
        let day: Option<Date> = d.parse().ok();
        let near = day.is_some_and(|dd| splits.iter().any(|s| (dd - *s).get_days().abs() <= 3));
        if near || c0 < 1.0 {
            continue;
        }
        if let Some(r) = RATIOS.iter().find(|r| (gap * **r - 1.0).abs() < 0.02) {
            let label = if *r < 1.0 {
                format!("1:{}", (1.0 / r).round())
            } else {
                format!("{}:1", r.round())
            };
            out.push(issue(
                "unrecorded_split",
                "warn",
                format!("open/close {gap:.3}, looks like a {label} split"),
                sym,
                d,
            ));
            continue;
        }
        let r = (c / c0).ln();
        if c0 >= 5.0 && r.abs() > 1.5f64.ln() && (r - med).abs() > 12.0 * 1.4826 * mad {
            out.push(issue(
                "outlier",
                "warn",
                format!("close {c0} → {c} ({:+.0}%)", (c / c0 - 1.0) * 100.0),
                sym,
                d,
            ));
        }
    }
    out
}

fn result(now: i64, last: &str, symbols: usize, issues: Vec<Value>, cap: usize) -> Value {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for i in &issues {
        *counts.entry(i["kind"].as_str().unwrap_or("").to_string()).or_default() += 1;
    }
    let mut sorted = issues.clone();
    sorted.sort_by(|a, b| {
        let k = |x: &Value| {
            (
                x["level"] != "error",
                x["kind"].as_str().unwrap_or("").to_string(),
                x["date"].as_str().unwrap_or("").to_string(),
            )
        };
        k(a).cmp(&k(b))
    });
    let mut seen: HashMap<String, usize> = HashMap::new();
    let kept: Vec<Value> = sorted
        .into_iter()
        .filter(|i| {
            let n = seen.entry(i["kind"].as_str().unwrap_or("").to_string()).or_default();
            *n += 1;
            *n <= cap
        })
        .collect();
    let status = if issues.iter().any(|i| i["level"] == "error") {
        "error"
    } else if issues.is_empty() {
        "ok"
    } else {
        "warn"
    };
    json!({
        "checked_at": norsty_core::time::zoned(now).strftime("%Y-%m-%dT%H:%M:%S%:z").to_string(),
        "last_closed": last,
        "symbols": symbols,
        "status": status,
        "counts": counts,
        "issues": kept,
    })
}

/// Runs the checks at `now` (epoch seconds) over the last `days` trading days.
pub fn check(store: &crate::Store, days: usize, now: i64) -> Value {
    check_capped(store, days, now, MAX_PER_KIND)
}

/// [`check`] keeping at most `cap` findings of each kind (`norsty data doctor`: all).
pub fn check_capped(store: &crate::Store, days: usize, now: i64, cap: usize) -> Value {
    let ny = norsty_core::time::zoned(now);
    let cutoff =
        if ny.hour() >= 20 { ny.date() } else { ny.date().yesterday().unwrap_or(ny.date()) };
    let cal = store.calendar_rows(None, Some(&cutoff.to_string())).unwrap_or_default();
    let last = cal.last().map_or(cutoff.to_string(), |c| c.date.clone());
    let tdays: Vec<String> = cal
        .iter()
        .rev()
        .take(days)
        .map(|c| c.date.clone())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let Some(first) = tdays.first().cloned() else {
        return result(
            now,
            &last,
            0,
            vec![issue("lag", "error", "no trading calendar".into(), "", "")],
            cap,
        );
    };
    let daily = store.daily_path();
    if !daily.exists() {
        return result(
            now,
            &last,
            0,
            vec![issue("lag", "error", "no daily bars".into(), "", "")],
            cap,
        );
    }
    let from = first
        .parse::<jiff::civil::Date>()
        .ok()
        .and_then(|d| d.checked_sub(jiff::Span::new().days(7)).ok())
        .map_or(i64::MIN, norsty_core::time::ny_midnight);
    let mut rows: Vec<Value> = Vec::new();
    let scanned = crate::daily::scan(
        &daily,
        Some(&["symbol", "ts", "o", "h", "l", "c", "v"]),
        &[crate::pq::Prune::TsRange("ts".into(), Some(from), None)],
        |f| {
            let (s, ts) = (f.strs("symbol"), f.i64s("ts"));
            let (o, h, l, c, v) = (f.f64s("o"), f.f64s("h"), f.f64s("l"), f.f64s("c"), f.f64s("v"));
            for i in 0..f.len() {
                let Some(t) = ts[i].filter(|t| *t >= from) else { continue };
                rows.push(json!({
                    "symbol": s[i], "d": norsty_core::time::ny_date(t).to_string(),
                    "o": o[i], "h": h[i], "l": l[i], "c": c[i], "v": v[i],
                }));
            }
            Ok(())
        },
    );
    rows.sort_by(|a, b| {
        (a["symbol"].as_str(), a["d"].as_str()).cmp(&(b["symbol"].as_str(), b["d"].as_str()))
    });
    let mut by_sym: BTreeMap<String, Vec<Bar>> = BTreeMap::new();
    let mut per_day: HashMap<String, usize> = HashMap::new();
    for r in rows {
        let d = r["d"].as_str().unwrap_or("").to_string();
        let g = |k: &str| r[k].as_f64().unwrap_or(0.0);
        by_sym.entry(r["symbol"].as_str().unwrap_or("").to_string()).or_default().push((
            d.clone(),
            g("o"),
            g("h"),
            g("l"),
            g("c"),
            g("v"),
        ));
        *per_day.entry(d).or_default() += 1;
    }
    let mut issues = Vec::new();
    if let Err(e) = scanned {
        issues.push(issue("read", "error", format!("daily bars: {e}"), "", ""));
    }
    let newest = per_day.keys().max().cloned();
    if newest.as_ref().is_none_or(|n| *n < last) {
        let behind = tdays.iter().filter(|d| newest.as_ref().is_none_or(|n| *d > n)).count();
        issues.push(issue(
            "lag",
            if behind > 1 { "error" } else { "warn" },
            format!(
                "daily bars through {}, last closed day {last}",
                newest.clone().unwrap_or_else(|| "None".into())
            ),
            "",
            "",
        ));
    }
    let span: Vec<String> =
        tdays.iter().filter(|d| newest.as_ref().is_some_and(|n| *d <= n)).cloned().collect();
    for d in &span {
        if per_day.get(d).copied().unwrap_or(0) == 0 {
            issues.push(issue("missing_day", "error", "no bars for any symbol".into(), "", d));
        }
    }
    let mut splits: HashMap<String, Vec<Date>> = HashMap::new();
    let sp = store.meta_path("splits");
    if sp.exists() {
        let f = crate::pq::read(&sp, Some(&["symbol", "ex_date"]), &[]).unwrap_or_default();
        let (ss, dd) = (f.strs("symbol"), f.strs("ex_date"));
        for r in (0..f.len()).map(|i| json!({"symbol": ss[i], "d": dd[i]})) {
            if let (Some(s), Some(d)) =
                (r["symbol"].as_str(), r["d"].as_str().and_then(|d| d.parse().ok()))
            {
                splits.entry(s.into()).or_default().push(d);
            }
        }
    }
    for (sym, bars) in &by_sym {
        issues.extend(symbol_checks(
            sym,
            bars,
            &span,
            splits.get(sym).map_or(&[][..], Vec::as_slice),
        ));
    }
    issues.extend(news_checks(store, &span, &last));
    result(now, &last, by_sym.len(), issues, cap)
}

fn news_checks(store: &crate::Store, span: &[String], last: &str) -> Vec<Value> {
    let dir = store.root().join("news");
    let any = walk_has_parquet(&dir);
    if !any {
        return vec![issue("lag", "warn", "no stored news".into(), "", "")];
    }
    let Some(first) = span.first() else { return Vec::new() };
    let first_t =
        first.parse::<jiff::civil::Date>().map_or(i64::MIN, norsty_core::time::ny_midnight);
    // By New York day of creation: items and the newest availability (UTC day).
    let mut days: BTreeMap<String, (usize, i64)> = BTreeMap::new();
    crate::news::scan(store.root(), None, &["created_at", "available_at"], |it| {
        let Some(c) = it.created_at.filter(|c| *c >= first_t) else { return };
        let e = days.entry(norsty_core::time::ny_date(c).to_string()).or_insert((0, i64::MIN));
        e.0 += 1;
        e.1 = e.1.max(it.available_at.unwrap_or(i64::MIN));
    });
    let utc_day = |t: i64| {
        jiff::Timestamp::from_second(t).map_or(String::new(), |x| {
            x.to_zoned_datetime(jiff::tz::TimeZone::UTC).date().to_string()
        })
    };
    let rows: Vec<Value> = days
        .into_iter()
        .map(|(d, (n, a))| json!({"d": d, "n": n, "a": (a > i64::MIN).then(|| utc_day(a))}))
        .collect();
    let have: std::collections::HashSet<&str> =
        rows.iter().filter_map(|r| r["d"].as_str()).collect();
    let mut out: Vec<Value> = span
        .iter()
        .filter(|d| !have.contains(d.as_str()))
        .map(|d| issue("empty_news_day", "warn", "no news stored".into(), "", d))
        .collect();
    let newest = rows.iter().filter_map(|r| r["a"].as_str()).max();
    if newest.is_none_or(|n| n < last) {
        out.push(issue(
            "lag",
            "warn",
            format!("news through {}", newest.unwrap_or("None")),
            "",
            "",
        ));
    }
    out
}

fn walk_has_parquet(p: &FsPath) -> bool {
    let Ok(d) = std::fs::read_dir(p) else { return false };
    d.filter_map(Result::ok).any(|e| {
        let p = e.path();
        if p.is_dir() {
            walk_has_parquet(&p)
        } else {
            p.extension().is_some_and(|x| x == "parquet")
        }
    })
}

/// The saved report, checked again when older than six hours.
pub fn latest(store: &crate::Store, data: &FsPath, now: i64) -> Value {
    let r = load(data);
    let age = r["checked_at"]
        .as_str()
        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
        .map_or(i64::MAX, |t| now - t.as_second());
    if age > 6 * 3600 {
        let r = check(store, 60, now);
        save(&r, data);
        return r;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::{Spec, build};
    use crate::pq::{Col, WriteOpts};

    fn demo() -> (tempfile::TempDir, i64) {
        let dir = tempfile::tempdir().unwrap();
        let spec = Spec {
            seed: 5,
            start: Date::new(2024, 1, 2).unwrap(),
            end: Date::new(2024, 3, 28).unwrap(),
        };
        build(dir.path(), &spec).unwrap();
        // The evening after the last built day, New York time.
        let evening = Date::new(2024, 3, 28)
            .unwrap()
            .at(21, 0, 0, 0)
            .in_tz("America/New_York")
            .unwrap()
            .timestamp()
            .as_second();
        (dir, evening)
    }

    fn kinds(report: &Value) -> Vec<String> {
        report["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i["kind"].as_str().map(str::to_owned))
            .collect()
    }

    /// The synthetic market has no bad bars, unrecorded splits or missing days; a bar with
    /// its high under its low is found, named by its symbol.
    #[test]
    fn a_bad_bar_is_found_on_a_clean_store() {
        let (dir, now) = demo();
        let store = crate::Store::open(dir.path()).unwrap();
        let clean = check(&store, 40, now);
        let found = kinds(&clean);
        for kind in ["bad_bar", "missing_day", "missing_bar", "outlier"] {
            assert!(!found.contains(&kind.to_owned()), "{kind} on the clean store: {clean}");
        }
        let daily = store.daily_path();
        let mut frame = crate::pq::read(&daily, None, &[]).unwrap();
        let (h, l) = (frame.f64s("h"), frame.f64s("l"));
        let row = frame.len() - 1;
        let mut broken = h;
        broken[row] = l[row].map(|low| low - 1.0);
        let at = frame.names.iter().position(|n| n == "h").unwrap();
        frame.cols[at] = Col::F64(broken);
        crate::pq::write(&daily, &frame, WriteOpts::default()).unwrap();
        let report = check(&crate::Store::open(dir.path()).unwrap(), 40, now);
        let bad: Vec<&Value> = report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == "bad_bar")
            .collect();
        assert_eq!(bad.len(), 1, "{report}");
        let symbol = frame.strs("symbol")[row].clone().unwrap();
        assert_eq!(bad[0]["symbol"], symbol.as_str());
        assert!(!headline(&report).is_empty());
    }

    /// A saved report reads back; a missing one is empty, with no headline.
    #[test]
    fn reports_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), json!({}));
        assert!(headline(&load(dir.path())).is_empty());
        let report = json!({"status": "ok", "issues": []});
        save(&report, dir.path());
        assert_eq!(load(dir.path()), report);
        assert_eq!(headline(&report), "Data checks pass");
    }
}
