//! The Rust store on the shared fixtures: `testdata/bars_vectors.json` (intraday bars from
//! raw 1m, sessions, splits) and the synthetic store `testdata/store/`.

use std::path::{Path, PathBuf};

use norsty_core::time::{ny_minute_str, parse_ny_minute};
use norsty_data::{Adjust, SessionSel, Store, cache::BarCache};
use serde_json::Value;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Writes the vectors' minutes, calendar and splits as a little store.
fn vector_store(dir: &Path, v: &Value) {
    use norsty_data::pq::{Col, Frame, WriteOpts, parse_date, write};
    let cal_rows: Vec<[String; 5]> = v["calendar"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            let c = d[2].as_str().unwrap().to_string();
            let sc = if c == "13:00" { "17:00" } else { "20:00" }.to_string();
            [d[0].as_str().unwrap().into(), d[1].as_str().unwrap().into(), c, "04:00".into(), sc]
        })
        .collect();
    let col = |k: usize| Col::Str(cal_rows.iter().map(|r| Some(r[k].clone())).collect());
    let w = WriteOpts::default();
    write(
        &dir.join("meta/calendar.parquet"),
        &Frame::new()
            .with("date", col(0))
            .with("open", col(1))
            .with("close", col(2))
            .with("session_open", col(3))
            .with("session_close", col(4)),
        w,
    )
    .unwrap();
    let sp = v["splits"].as_array().unwrap();
    write(
        &dir.join("meta/splits.parquet"),
        &Frame::new()
            .with("symbol", Col::Str(sp.iter().map(|_| Some("TEST".to_string())).collect()))
            .with(
                "ex_date",
                Col::Date(sp.iter().map(|s| parse_date(s[0].as_str().unwrap())).collect()),
            )
            .with("ratio", Col::F64(sp.iter().map(|s| s[1].as_f64()).collect())),
        w,
    )
    .unwrap();
    // Sessions tagged by the calendar as ingest does; minutes outside are dropped.
    let cal = norsty_core::calendar::Calendar::from_rows(
        cal_rows.iter().map(|r| [r[0].as_str(), &r[1], &r[2], &r[3], &r[4]]),
    );
    let mut tagged = Vec::new();
    let mut rows: Vec<(i64, [i64; 5], String)> = Vec::new();
    for m in v["minutes"].as_array().unwrap() {
        let t = parse_ny_minute(m[0].as_str().unwrap()).unwrap();
        if let Some(s) = cal.session_at(t) {
            tagged.push(s.as_str().to_string());
            let px = |k: usize| (m[k].as_f64().unwrap() * 1e4).round() as i64;
            rows.push((
                t,
                [px(1), px(2), px(3), px(4), m[5].as_i64().unwrap()],
                s.as_str().to_string(),
            ));
        }
    }
    let want: Vec<String> =
        v["sessions"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().into()).collect();
    assert_eq!(tagged, want, "sessions tagged by the calendar");
    rows.sort_by_key(|r| r.0);
    let ints = |k: usize| Col::I64(rows.iter().map(|r| Some(r.1[k])).collect());
    write(
        &dir.join("bars/tf=1/year=2025/TEST.parquet"),
        &Frame::new()
            .with("ts", Col::Ts(rows.iter().map(|r| Some(r.0)).collect()))
            .with("o", ints(0))
            .with("h", ints(1))
            .with("l", ints(2))
            .with("c", ints(3))
            .with("v", ints(4))
            .with("session", Col::Str(rows.iter().map(|r| Some(r.2.clone())).collect())),
        w,
    )
    .unwrap();
}

#[test]
fn intraday_bars_match_the_shared_vectors() {
    let v: Value =
        serde_json::from_slice(&std::fs::read(repo().join("testdata/bars_vectors.json")).unwrap())
            .unwrap();
    let dir = tempfile::tempdir().unwrap();
    vector_store(dir.path(), &v);
    let store = Store::open(dir.path()).unwrap();
    for case in v["cases"].as_array().unwrap() {
        let tf = case["tf"].as_str().unwrap();
        let session = SessionSel::parse(case["session"].as_str().unwrap()).unwrap();
        let adjust = Adjust::parse(case["adjust"].as_str().unwrap()).unwrap();
        let b = store.bars("TEST", tf, None, None, None, session, adjust).unwrap();
        let want = case["bars"].as_array().unwrap();
        assert_eq!(b.len(), want.len(), "{case}");
        for (i, w) in want.iter().enumerate() {
            let name = format!("{tf} {session:?} {adjust:?} bar {i}");
            assert_eq!(ny_minute_str(b.t[i]), w[0].as_str().unwrap(), "{name}");
            for (k, got) in [b.o[i], b.h[i], b.l[i], b.c[i], b.v[i]].iter().enumerate() {
                let e = w[k + 1].as_f64().unwrap();
                assert!((got - e).abs() < 1e-9, "{name} field {k}: {got} vs {e}");
            }
        }
    }
}

fn fixture() -> Store {
    Store::open(repo().join("testdata/store")).unwrap()
}

#[test]
fn daily_bars_are_split_adjusted() {
    let s = fixture();
    let raw = s
        .bars(
            "NVDA",
            "1d",
            Some("2024-06-05"),
            Some("2024-06-13"),
            None,
            SessionSel::Rth,
            Adjust::Raw,
        )
        .unwrap();
    let adj = s
        .bars(
            "NVDA",
            "1d",
            Some("2024-06-05"),
            Some("2024-06-13"),
            None,
            SessionSel::Rth,
            Adjust::Split,
        )
        .unwrap();
    assert_eq!(raw.len(), adj.len());
    // Before the split the raw price is ten times the adjusted one; after, the same.
    assert!((raw.c[0] / adj.c[0] - 10.0).abs() < 1e-9);
    assert!((raw.c[raw.len() - 1] - adj.c[adj.len() - 1]).abs() < 1e-9);
    let w = s.bars("AAPL", "1w", None, None, Some(10), SessionSel::Rth, Adjust::Split).unwrap();
    assert_eq!(w.len(), 10);
    assert!(s.bars("ZZZZ", "1d", None, None, None, SessionSel::Rth, Adjust::Split).is_err());
}

#[test]
fn symbols_calendar_sparklines_liquid() {
    let s = fixture();
    let rows = s.symbols("AA", 5).unwrap();
    assert_eq!(rows[0].symbol, "AAPL");
    let cal = s.calendar().unwrap();
    assert!(cal.len() > 1000);
    let sp = s.sparklines(&["AAPL".into(), "SPY".into()], 30).unwrap();
    assert_eq!(sp["AAPL"].c.len(), 30);
    let liq = s.liquid("2026-01-01", 10e6, 60).unwrap();
    assert!(liq.contains(&"SPY".to_string()));
    let top = s.top_by_dollar_volume(3, "2025-01-01", Some("2025-04-01"), &[], &[]).unwrap();
    assert!(!top.is_empty() && top[0].1.len() == 3);
    assert!(!s.dividends("KO").unwrap().is_empty());
}

#[test]
fn mapped_cache_equals_the_query() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("store");
    copy_dir(&repo().join("testdata/store"), &copy);
    let s = Store::open(&copy).unwrap();
    let q = s.bars("MSFT", "1d", None, None, None, SessionSel::Rth, Adjust::Split).unwrap();
    let m = BarCache::new(&s).daily("MSFT").unwrap();
    assert_eq!(m.to_bars(), q);
    let again = BarCache::new(&s).daily("MSFT").unwrap();
    assert_eq!(again.times().concat(), q.t);
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

#[test]
fn arrow_frame_fixture_for_the_app() {
    // An Arrow IPC fixture with the same bars as JSON, for readers outside Rust.
    let s = fixture();
    let b = s.bars("AAPL", "1d", None, None, Some(50), SessionSel::Rth, Adjust::Split).unwrap();
    let bytes = norsty_data::cache::ipc_stream(&b).unwrap();
    let dir = repo().join("testdata/frames");
    std::fs::create_dir_all(&dir).unwrap();
    let json = serde_json::json!({"t": b.t, "o": b.o, "h": b.h, "l": b.l, "c": b.c, "v": b.v});
    let want = serde_json::to_string(&json).unwrap();
    // Written once; checked after that (the fixture is in git).
    let (fa, fj) = (dir.join("aapl_50.arrow"), dir.join("aapl_50.json"));
    if !fa.exists() {
        std::fs::write(&fa, &bytes).unwrap();
        std::fs::write(&fj, &want).unwrap();
    }
    assert_eq!(std::fs::read(&fa).unwrap(), bytes);
    // Compared as values: serde_json orders keys by insertion or alphabetically depending on
    // the features the build unifies, so the text differs between cargo test and nextest.
    let stored: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&fj).unwrap()).unwrap();
    assert_eq!(stored, json);
}

#[test]
fn the_time_machine_sees_only_closed_bars() {
    use norsty_core::clock::{Clock, TravelClock};
    let clock = std::sync::Arc::new(TravelClock::new());
    let s = Store::with_clock(repo().join("testdata/store"), clock.clone()).unwrap();
    let all = s.bars("NVDA", "1d", None, None, None, SessionSel::Rth, Adjust::Split).unwrap();
    assert!(all.len() > 20);
    // 2024-06-12 at 15:59 New York: that day's bar has not closed yet.
    let at = norsty_core::time::ny_at(jiff::civil::date(2024, 6, 12), 15, 59);
    clock.go(at * 1000, 0.0, true);
    let then = s.bars("NVDA", "1d", None, None, Some(5), SessionSel::Rth, Adjust::Split).unwrap();
    assert_eq!(then.len(), 5);
    let last = norsty_core::time::ny_date(*then.t.last().unwrap());
    assert_eq!(last, jiff::civil::date(2024, 6, 11));
    // A minute later it has.
    clock.go((at + 60) * 1000, 0.0, true);
    let after = s.bars("NVDA", "1d", None, None, Some(5), SessionSel::Rth, Adjust::Split).unwrap();
    assert_eq!(
        norsty_core::time::ny_date(*after.t.last().unwrap()),
        jiff::civil::date(2024, 6, 12)
    );
    clock.live();
    assert_eq!(
        s.bars("NVDA", "1d", None, None, None, SessionSel::Rth, Adjust::Split).unwrap().len(),
        all.len()
    );
    let _ = clock.now();
}

#[test]
fn a_cache_file_whose_footer_claims_more_than_the_file_is_an_error() {
    use norsty_data::cache::MappedBars;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.arrow");
    let mut bytes = vec![0u8; 16];
    bytes.extend_from_slice(&65_535i32.to_le_bytes());
    bytes.extend_from_slice(b"ARROW1");
    std::fs::write(&path, bytes).unwrap();
    assert!(MappedBars::open(&path).is_err());
}
