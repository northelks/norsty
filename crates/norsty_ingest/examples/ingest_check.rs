//! D1 checks of the ingest writes on a copy of a data root (never the real one):
//! `cargo run --release -p norsty_ingest --example ingest_check -- data /tmp/copy`.
//! Recomputes the universe and compares it with the one in `data`, then upserts a few
//! rows into a copy of the daily bars and checks the result.

use norsty_data::pq;
use norsty_ingest::{layout::Layout, meta, write};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (src, dst) = (std::path::PathBuf::from(&a[0]), std::path::PathBuf::from(&a[1]));
    assert!(dst != src, "the copy must be another folder");
    std::fs::create_dir_all(dst.join("meta")).unwrap();
    std::fs::create_dir_all(dst.join("bars/tf=1440")).unwrap();
    for f in ["assets", "calendar", "universe"] {
        std::fs::copy(src.join(format!("meta/{f}.parquet")), dst.join(format!("meta/{f}.parquet")))
            .unwrap();
    }
    std::fs::copy(src.join("bars/tf=1440/daily.parquet"), dst.join("bars/tf=1440/daily.parquet"))
        .unwrap();
    let l = Layout::new(&dst);
    let t0 = std::time::Instant::now();
    let n = meta::recompute_universe(&l).unwrap();
    println!("universe: {n} rows in {:.1} s", t0.elapsed().as_secs_f64());
    let old = pq::read(&src.join("meta/universe.parquet"), None, &[]).unwrap();
    let new = pq::read(&dst.join("meta/universe.parquet"), None, &[]).unwrap();
    println!("old {} rows, new {} rows", old.len(), new.len());
    let (os, ns) = (old.strs("symbol"), new.strs("symbol"));
    let same_order = os == ns;
    println!("same symbols in the same order: {same_order}");
    for c in &old.names {
        let (x, y) = (old.f64s(c), new.f64s(c));
        let diff = if old.col(c).is_some_and(|k| matches!(k, pq::Col::Str(_))) {
            usize::from(old.strs(c) != new.strs(c))
        } else {
            x.iter()
                .zip(&y)
                .filter(|(a, b)| match (a, b) {
                    (Some(a), Some(b)) => (a - b).abs() > 1e-9 * a.abs().max(1.0),
                    (None, None) => false,
                    _ => true,
                })
                .count()
        };
        println!("  {c}: {diff} differ{}", if new.has(c) { "" } else { " (missing)" });
    }
    // Upsert: the last row of AAPL changed, and one new day.
    let d = l.daily();
    let before = pq::row_count(&d).unwrap();
    let f = pq::read(&d, None, &[pq::Prune::StrIn("symbol".into(), vec!["AAPL".into()])]).unwrap();
    let rows: Vec<usize> =
        (0..f.len()).filter(|&i| f.strs("symbol")[i].as_deref() == Some("AAPL")).collect();
    let last = *rows.last().unwrap();
    let mut up = f.take(&[last, last]);
    if let pq::Col::Ts(ts) = &mut up.cols[up.names.iter().position(|n| n == "ts").unwrap()] {
        ts[1] = ts[1].map(|t| t + 86400 * 400);
    }
    if let pq::Col::F64(c) = &mut up.cols[up.names.iter().position(|n| n == "c").unwrap()] {
        c[0] = Some(12345.0);
    }
    let t0 = std::time::Instant::now();
    let n = write::merge_write(&up, &d, &["symbol", "ts"], &[], false).unwrap();
    println!("daily merge: {before} → {n} rows in {:.1} s", t0.elapsed().as_secs_f64());
    let g = pq::read(&d, None, &[pq::Prune::StrIn("symbol".into(), vec!["AAPL".into()])]).unwrap();
    let c: Vec<Option<f64>> = (0..g.len())
        .filter(|&i| g.strs("symbol")[i].as_deref() == Some("AAPL"))
        .map(|i| g.f64s("c")[i])
        .collect();
    println!("AAPL rows {} → {}, the changed close {:?}", rows.len(), c.len(), c[c.len() - 2]);
    let ts = g.i64s("ts");
    let s = g.strs("symbol");
    let sorted = (1..g.len()).all(|i| (s[i - 1].clone(), ts[i - 1]) <= (s[i].clone(), ts[i]));
    println!("sorted by symbol, ts in the read group: {sorted}");
    minutes_round_trip(&src, &dst);
    other_round_trips(&src, &dst);
}

/// The 1m round trip: a year file back to raw bars, written again through the ingest.
#[allow(dead_code)]
pub fn minutes_round_trip(src: &std::path::Path, dst: &std::path::Path) {
    let file = src.join("bars/tf=1/year=2024/AAPL.parquet");
    let f = pq::read(&file, None, &[]).unwrap();
    let ts = f.i64s("ts");
    let px = |c: &str| f.f64s(c).into_iter().map(|x| x.unwrap_or(0.0) / 1e4).collect::<Vec<_>>();
    let (o, h, l, c, vw) = (px("o"), px("h"), px("l"), px("c"), f.f64s("vw"));
    let (v, n) = (f.f64s("v"), f.i64s("n"));
    let raw: Vec<norsty_ingest::bars::Raw> = (0..f.len())
        .map(|i| norsty_ingest::bars::Raw {
            symbol: "AAPL".into(),
            t: jiff::Timestamp::from_second(ts[i].unwrap()).unwrap().to_string(),
            o: o[i],
            h: h[i],
            l: l[i],
            c: c[i],
            v: v[i].unwrap_or(0.0),
            n: n[i],
            vw: vw[i].map(|x| x / 1e4),
        })
        .collect();
    let l2 = Layout::new(dst);
    let cal = norsty_ingest::layout::Calendar::load(&l2).unwrap();
    let t0 = std::time::Instant::now();
    let k = norsty_ingest::bars::minutes_of(&l2, &cal, &raw).unwrap();
    println!("minutes: {k} of {} rows written in {:.2} s", raw.len(), t0.elapsed().as_secs_f64());
    let g = pq::read(&l2.minute("AAPL", 2024), None, &[]).unwrap();
    println!("round trip equal: {}", f == g);
    if f != g {
        for name in &f.names {
            let same = f.col(name) == g.col(name);
            println!("  {name}: {}", if same { "same" } else { "differs" });
        }
    }
}

/// News (a list column) and splits merged into empty copies come back the same.
#[allow(dead_code)]
pub fn other_round_trips(src: &std::path::Path, dst: &std::path::Path) {
    for (rel, keys, order, delta) in [
        ("news/year=2025/month=03.parquet", vec!["id"], vec!["created_at", "id"], false),
        ("meta/splits.parquet", vec!["symbol", "ex_date"], vec![], false),
    ] {
        let f = pq::read(&src.join(rel), None, &[]).unwrap();
        let out = dst.join("rt").join(rel);
        write::merge_write(&f, &out, &keys, &order, delta).unwrap();
        // Merging the same rows again changes nothing.
        write::merge_write(&f, &out, &keys, &order, delta).unwrap();
        let g = pq::read(&out, None, &[]).unwrap();
        let sorted = f.sorted(if order.is_empty() { &keys } else { &order });
        println!("{rel}: {} rows, equal after two merges: {}", f.len(), sorted == g);
    }
}
