//! `norsty shapes index | similar SYMBOL | bench`: every finished stretch of
//! [`WINDOW`] columns of the universe's daily 1% x 3 charts as a point in Qdrant Edge, with a
//! dense shape vector and BM25 words of its tokens; a search finds similar stretches known by
//! a moment and shows what followed them, but only what followed by that moment.

use std::collections::BTreeMap;
use std::time::Instant;

use norsty_pnf::patterns::{self, Event, Rules};
use norsty_pnf::sequence::{Rel, Sequence, Token, WINDOW, align, shape, words};
use norsty_pnf::{Method, ScaleKind};
use norsty_search::vindex::{Search, VPoint, VectorIndex, open_dim, point_id};
use serde_json::{Map, Value, json};

/// Bars after a stretch became known over which its outcome is measured.
const HORIZON: usize = 20;
const COLLECTION: &str = "pnf_shapes";

#[derive(Debug, clap::Args)]
pub struct Args {
    /// index | similar | bench
    what: String,
    /// The symbol for `similar`.
    symbol: Option<String>,
    /// The moment of `similar` (YYYY-MM-DD); the newest finished stretch by then.
    #[arg(long)]
    as_of: Option<String>,
    #[arg(long, default_value_t = 20)]
    k: usize,
    /// dense | sparse | hybrid
    #[arg(long, default_value = "hybrid")]
    mode: String,
    /// Exact search instead of HNSW.
    #[arg(long)]
    exact: bool,
}

fn settings() -> norsty_core::config::Settings {
    norsty_core::config::Settings::load()
}

fn index() -> anyhow::Result<Box<dyn VectorIndex>> {
    Ok(open_dim(&settings().data.join("vectors"), COLLECTION, WINDOW * 3)?)
}

/// A symbol's sequence on the daily 1% x 3 close chart, its closes and bar times.
fn sequence(
    store: &norsty_data::Store,
    sym: &str,
) -> anyhow::Result<(Sequence, Vec<Event>, Vec<f64>, Vec<i64>)> {
    let bars = store.bars(
        sym,
        "1d",
        None,
        None,
        None,
        norsty_data::SessionSel::Rth,
        norsty_data::Adjust::Split,
    )?;
    let s = norsty_pnf::Series { close: &bars.c, high: None, low: None, open: None };
    let chart = norsty_pnf::build(s, 1.0, 3, Method::Close, ScaleKind::Pct)?;
    let events = patterns::find(&chart, &Rules::default());
    Ok((Sequence::of(&chart), events, bars.c, bars.t))
}

/// The points of a symbol: the window ending at column `k` is known when column `k + 1`
/// starts; its outcome (the close `HORIZON` bars later against the close then) is known
/// `HORIZON` bars after that.
/// The label of the window ending at column `k`: the chapter-3 pattern and side of the last
/// event in that column (`Double Buy`), or `none`. Known with the column, so with the point.
fn label(events: &[Event], k: usize) -> String {
    events.iter().rev().find(|e| e.column == k).map_or_else(
        || "none".to_owned(),
        |e| {
            let debug = format!("{:?}", e.pattern);
            let name = debug.split([' ', '{']).next().unwrap_or_default().to_owned();
            format!("{name} {:?}", e.side)
        },
    )
}

fn points(sym: &str, g: &Sequence, events: &[Event], closes: &[f64], times: &[i64]) -> Vec<VPoint> {
    let mut out = Vec::new();
    for k in (WINDOW - 1)..g.tokens.len().saturating_sub(1) {
        let win = &g.tokens[k + 1 - WINDOW..=k];
        let bar = g.tokens[k + 1].i0;
        let Some(&known_at) = times.get(bar) else { continue };
        let mut p = Map::new();
        p.insert("symbol".into(), json!(sym));
        p.insert("column".into(), json!(k));
        p.insert("bar".into(), json!(bar));
        p.insert("date".into(), json!(date(known_at)));
        p.insert("text".into(), json!(words(win)));
        p.insert("label".into(), json!(label(events, k)));
        if let (Some(&now), Some(&later), Some(&at)) =
            (closes.get(bar), closes.get(bar + HORIZON), times.get(bar + HORIZON))
            && now > 0.0
        {
            p.insert("ret".into(), json!(later / now - 1.0));
            p.insert("ret_known_at".into(), json!(at));
        }
        out.push(VPoint {
            id: point_id(&format!("{sym}|1x3|{k}")),
            vector: shape(win),
            known_at,
            payload: p,
        });
    }
    out
}

fn universe() -> anyhow::Result<Vec<String>> {
    let layout = norsty_ingest::layout::Layout::new(&settings().data);
    Ok(norsty_ingest::meta::universe(&layout)?)
}

fn build_index() -> anyhow::Result<Value> {
    let store = norsty_data::Store::open(settings().data)?;
    let ix = index()?;
    let t0 = Instant::now();
    let (mut n, mut symbols) = (0usize, 0usize);
    for sym in universe()? {
        let Ok((g, events, closes, times)) = sequence(&store, &sym) else { continue };
        let pts = points(&sym, &g, &events, &closes, &times);
        n += pts.len();
        symbols += 1;
        for chunk in pts.chunks(2000) {
            ix.upsert(chunk.to_vec())?;
        }
    }
    let optimised = ix.optimize()?;
    Ok(json!({ "points": n, "symbols": symbols, "count": ix.count()?,
        "seconds": t0.elapsed().as_secs_f64(), "optimised": optimised }))
}

fn date(t: i64) -> String {
    jiff::Timestamp::from_second(t)
        .map(|ts| ts.to_zoned_datetime(jiff::tz::TimeZone::UTC).date().to_string())
        .unwrap_or_default()
}

fn query_of(p: &VPoint, mode: &str, k: usize, exact: bool) -> Search {
    Search {
        vector: (mode != "sparse").then(|| p.vector.clone()),
        text: (mode != "dense").then(|| p.payload["text"].as_str().unwrap_or("").to_owned()),
        like: Vec::new(),
        unlike: Vec::new(),
        as_of: p.known_at,
        since: None,
        must: Vec::new(),
        must_not: vec![("symbol".into(), p.payload["symbol"].clone())],
        k,
        exact,
        threshold: None,
        half_life: None,
        mmr: None,
        group_by: None,
    }
}

fn similar(args: &Args) -> anyhow::Result<Value> {
    let sym = args.symbol.as_deref().unwrap_or_default().to_uppercase();
    anyhow::ensure!(!sym.is_empty(), "norsty shapes similar SYMBOL");
    let store = norsty_data::Store::open(settings().data)?;
    let (g, events, closes, times) = sequence(&store, &sym)?;
    let as_of = match &args.as_of {
        Some(d) => {
            let day: jiff::civil::Date = d.parse()?;
            day.to_zoned_datetime(jiff::tz::TimeZone::UTC)?.timestamp().as_second() + 86_399
        }
        None => i64::MAX,
    };
    let pts = points(&sym, &g, &events, &closes, &times);
    let q = pts
        .iter()
        .rev()
        .find(|p| p.known_at <= as_of)
        .ok_or_else(|| anyhow::anyhow!("no finished stretch of {sym} by then"))?;
    let hits = index()?.search(&query_of(q, &args.mode, args.k, args.exact))?;
    // What followed a hit comes only when it was known by the query's moment: the index
    // cuts a later `ret` (`vindex::mask_later`).
    let rows: Vec<Value> = hits
        .iter()
        .map(|h| {
            json!({
                "symbol": h.payload["symbol"],
                "date": h.payload["date"],
                "score": h.score,
                "words": h.payload["text"],
                "ret": h.payload.get("ret").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let rets: Vec<f64> = rows.iter().filter_map(|r| r["ret"].as_f64()).collect();
    let mean =
        if rets.is_empty() { None } else { Some(rets.iter().sum::<f64>() / rets.len() as f64) };
    Ok(json!({
        "symbol": sym, "as_of": date(q.known_at), "query": q.payload["text"],
        "mode": args.mode, "hits": rows, "mean_ret_known": mean,
        "note": "past stretches only; a hit's outcome shows only if it was known by as_of",
    }))
}

fn bench(args: &Args) -> anyhow::Result<Value> {
    let ix = index()?;
    let all = ix.all()?;
    anyhow::ensure!(!all.is_empty(), "the index is empty: run norsty shapes index");
    // Every n-th point as a query, at the moment it became known.
    let step = (all.len() / 200).max(1);
    let qs: Vec<&VPoint> = all.iter().step_by(step).take(200).collect();
    let mut out = Map::new();
    for mode in ["dense", "sparse", "hybrid"] {
        let mut lat_approx = Vec::new();
        let mut lat_exact = Vec::new();
        let mut recall = Vec::new();
        for p in &qs {
            let t0 = Instant::now();
            let a = ix.search(&query_of(p, mode, args.k, false))?;
            lat_approx.push(t0.elapsed().as_secs_f64() * 1e3);
            let t1 = Instant::now();
            let e = ix.search(&query_of(p, mode, args.k, true))?;
            lat_exact.push(t1.elapsed().as_secs_f64() * 1e3);
            if !e.is_empty() {
                let got = a.iter().filter(|h| e.iter().any(|x| x.id == h.id)).count();
                recall.push(got as f64 / e.len() as f64);
            }
        }
        let pct = |v: &mut Vec<f64>, q: f64| {
            v.sort_by(f64::total_cmp);
            v.get(((v.len() as f64 - 1.0) * q) as usize).copied().unwrap_or(0.0)
        };
        let r =
            if recall.is_empty() { 0.0 } else { recall.iter().sum::<f64>() / recall.len() as f64 };
        out.insert(
            mode.into(),
            json!({
                "recall_at_k": r,
                "approx_ms_p50": pct(&mut lat_approx, 0.5), "approx_ms_p95": pct(&mut lat_approx, 0.95),
                "exact_ms_p50": pct(&mut lat_exact, 0.5), "exact_ms_p95": pct(&mut lat_exact, 0.95),
            }),
        );
    }
    Ok(json!({ "points": all.len(), "queries": qs.len(), "k": args.k, "modes": out,
        "leaked": ix.leaked() }))
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let out = match args.what.as_str() {
        "index" => build_index()?,
        "similar" => similar(args)?,
        "bench" => bench(args)?,
        "gate" => gate()?,
        "labels" => labels(args)?,
        other => anyhow::bail!("norsty shapes index|similar|bench|gate|labels, not {other}"),
    };
    println!("{out}");
    Ok(())
}

/// Tokens back from BM25 words (`x2u`): kind, a length inside the bucket, the mark; enough
/// for the alignment's substitution scores, which read only those.
fn tokens_of(words: &str) -> Vec<Token> {
    words
        .split(' ')
        .filter(|w| w.len() == 3)
        .filter_map(|w| {
            let b = w.as_bytes();
            let kind = match b[0] {
                b'x' => norsty_pnf::Kind::X,
                b'o' => norsty_pnf::Kind::O,
                _ => return None,
            };
            let len = match b[1] {
                b'1' => 2,
                b'2' => 5,
                b'3' => 8,
                _ => 12,
            };
            let rel = match b[2] {
                b'u' => Rel::Higher,
                b'e' => Rel::Level,
                b'd' => Rel::Lower,
                _ => Rel::First,
            };
            Some(Token { kind, len, step: 1, rel, i0: 0, i1: 0 })
        })
        .collect()
}

/// Spearman's rank correlation.
fn spearman(a: &[f64], b: &[f64]) -> f64 {
    let rank = |v: &[f64]| {
        let mut idx: Vec<usize> = (0..v.len()).collect();
        idx.sort_by(|&i, &j| v[i].total_cmp(&v[j]));
        let mut r = vec![0.0; v.len()];
        for (k, &i) in idx.iter().enumerate() {
            r[i] = k as f64;
        }
        r
    };
    let (ra, rb) = (rank(a), rank(b));
    let n = ra.len() as f64;
    let (ma, mb) = (ra.iter().sum::<f64>() / n, rb.iter().sum::<f64>() / n);
    let cov: f64 = ra.iter().zip(&rb).map(|(x, y)| (x - ma) * (y - mb)).sum();
    let va: f64 = ra.iter().map(|x| (x - ma).powi(2)).sum();
    let vb: f64 = rb.iter().map(|y| (y - mb).powi(2)).sum();
    if va > 0.0 && vb > 0.0 { cov / (va * vb).sqrt() } else { 0.0 }
}

/// The information coefficient with a bootstrap 90% interval, and the top-minus-bottom
/// quintile spread of the actual returns.
fn score(pred: &[f64], actual: &[f64]) -> Value {
    let ic = spearman(pred, actual);
    let n = pred.len();
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n.max(1) as u64) as usize
    };
    let mut ics: Vec<f64> = (0..300)
        .map(|_| {
            let idx: Vec<usize> = (0..n).map(|_| next()).collect();
            let p: Vec<f64> = idx.iter().map(|&i| pred[i]).collect();
            let a: Vec<f64> = idx.iter().map(|&i| actual[i]).collect();
            spearman(&p, &a)
        })
        .collect();
    ics.sort_by(f64::total_cmp);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| pred[i].total_cmp(&pred[j]));
    let q = n / 5;
    let mean = |ix: &[usize]| ix.iter().map(|&i| actual[i]).sum::<f64>() / ix.len().max(1) as f64;
    let spread = mean(&order[n - q..]) - mean(&order[..q]);
    json!({ "ic": ic, "ic_p05": ics[15], "ic_p95": ics[284], "top_minus_bottom": spread })
}

/// The P8.4 gate: on the held-out period (stretches known from 2023 on), does the mean
/// outcome of similar past stretches rank the stretch's own outcome better than the mean
/// outcome of random past stretches known by the same moment?
fn gate() -> anyhow::Result<Value> {
    let ix = index()?;
    let mut all = ix.all()?;
    all.retain(|p| p.payload.get("ret").unwrap_or(&Value::Null).is_number());
    anyhow::ensure!(!all.is_empty(), "the index is empty: run norsty shapes index");
    let held_out = jiff::civil::date(2023, 1, 1)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)?
        .timestamp()
        .as_second();
    // Outcomes in the order they became known, for the random baseline.
    let mut by_known: Vec<(i64, f64)> = all
        .iter()
        .filter_map(|p| {
            Some((
                p.payload.get("ret_known_at").unwrap_or(&Value::Null).as_i64()?,
                p.payload.get("ret").unwrap_or(&Value::Null).as_f64()?,
            ))
        })
        .collect();
    by_known.sort_by(|a, b| a.0.cmp(&b.0));
    let queries: Vec<&VPoint> = all.iter().filter(|p| p.known_at >= held_out).collect();
    let step = (queries.len() / 1500).max(1);
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let (mut actual, mut hybrid, mut aligned, mut random) = (vec![], vec![], vec![], vec![]);
    for q in queries.iter().step_by(step) {
        let Some(ret) = q.payload.get("ret").unwrap_or(&Value::Null).as_f64() else { continue };
        let hits = ix.search(&query_of(q, "hybrid", 100, false))?;
        // Only outcomes known by the query's moment.
        let known: Vec<(f64, i32)> = hits
            .iter()
            .filter(|h| h.payload["ret_known_at"].as_i64().is_some_and(|t| t <= q.known_at))
            .filter_map(|h| {
                let r = h.payload["ret"].as_f64()?;
                let a = align(
                    &tokens_of(q.payload.get("text").unwrap_or(&Value::Null).as_str()?),
                    &tokens_of(h.payload["text"].as_str()?),
                );
                Some((r, a))
            })
            .collect();
        let upto = by_known.partition_point(|x| x.0 <= q.known_at);
        if known.len() < 10 || upto < 100 {
            continue;
        }
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let top: Vec<f64> = known.iter().take(20).map(|x| x.0).collect();
        let mut by_align = known;
        by_align.sort_by(|a, b| b.1.cmp(&a.1));
        let best: Vec<f64> = by_align.iter().take(20).map(|x| x.0).collect();
        let rnd: Vec<f64> = (0..20)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                by_known[(seed % upto as u64) as usize].1
            })
            .collect();
        actual.push(ret);
        hybrid.push(mean(&top));
        aligned.push(mean(&best));
        random.push(mean(&rnd));
    }
    Ok(json!({
        "queries": actual.len(),
        "held_out_from": "2023-01-01",
        "horizon_bars": HORIZON,
        "hybrid": score(&hybrid, &actual),
        "hybrid_aligned": score(&aligned, &actual),
        "random_baseline": score(&random, &actual),
        "rule": "passes when an IC interval of the similar stretches lies above zero and above the random baseline's IC",
    }))
}

/// The retrieval gate (plan L7): on the held-out period, how often the stretches a search
/// returns carry the query's own chapter-3 label (the pattern and side of its last column's
/// event), against a random pick of stretches known by the same moment (the label's base
/// rate). Sparse is BM25 over the tokens, dense the hand-made shape vector, hybrid both.
fn labels(args: &Args) -> anyhow::Result<Value> {
    let ix = index()?;
    let all = ix.all()?;
    anyhow::ensure!(
        all.iter().any(|p| p.payload.contains_key("label")),
        "the index has no labels: run norsty shapes index again"
    );
    let held_out = jiff::civil::date(2023, 1, 1)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)?
        .timestamp()
        .as_second();
    let label_of =
        |p: &VPoint| p.payload.get("label").and_then(Value::as_str).unwrap_or("none").to_owned();
    // Points in the order they became known, for the base rate as of a moment.
    let mut by_known: Vec<(i64, String)> = all.iter().map(|p| (p.known_at, label_of(p))).collect();
    by_known.sort();
    let queries: Vec<&VPoint> =
        all.iter().filter(|p| p.known_at >= held_out && label_of(p) != "none").collect();
    let step = (queries.len() / 600).max(1);
    let k = args.k;
    let modes = ["hybrid", "sparse", "dense"];
    // Per mode: precision@k summed, hits (at least one same label in k), queries.
    let mut sums: BTreeMap<&str, (f64, usize, usize)> = BTreeMap::new();
    let mut base = (0.0f64, 0.0f64, 0usize);
    let mut per_label: BTreeMap<String, (f64, f64, usize)> = BTreeMap::new();
    for q in queries.iter().step_by(step) {
        let want = label_of(q);
        let upto = by_known.partition_point(|x| x.0 <= q.known_at);
        if upto < 1000 {
            continue;
        }
        let prior = by_known[..upto].iter().filter(|x| x.1 == want).count() as f64 / upto as f64;
        base.0 += prior;
        base.1 += 1.0 - (1.0 - prior).powi(i32::try_from(k).unwrap_or(i32::MAX));
        base.2 += 1;
        for mode in modes {
            let hits = ix.search(&query_of(q, mode, k, false))?;
            let same =
                hits.iter().filter(|h| h.payload["label"].as_str() == Some(want.as_str())).count();
            let entry = sums.entry(mode).or_insert((0.0, 0, 0));
            entry.0 += same as f64 / k.max(1) as f64;
            entry.1 += usize::from(same > 0);
            entry.2 += 1;
            if mode == "hybrid" {
                let l = per_label.entry(want.clone()).or_insert((0.0, 0.0, 0));
                l.0 += same as f64 / k.max(1) as f64;
                l.1 += prior;
                l.2 += 1;
            }
        }
    }
    let n = base.2.max(1) as f64;
    let modes_out: Map<String, Value> = sums
        .iter()
        .map(|(mode, (p, h, q))| {
            let q = (*q).max(1) as f64;
            ((*mode).to_owned(), json!({ "precision_at_k": p / q, "hit_at_k": *h as f64 / q }))
        })
        .collect();
    let labels_out: Map<String, Value> = per_label
        .into_iter()
        .filter(|(_, v)| v.2 >= 10)
        .map(|(l, (p, b, q))| (l, json!({ "queries": q, "hybrid_precision": p / q as f64, "base_rate": b / q as f64 })))
        .collect();
    Ok(json!({
        "queries": base.2, "k": k, "held_out_from": "2023-01-01",
        "modes": modes_out,
        "random_pick": { "precision_at_k": base.0 / n, "hit_at_k": base.1 / n },
        "by_label": labels_out,
        "rule": "passes when a mode's precision@k is above the random pick's (the label's base rate as of the query)",
    }))
}

/// Bars before a hit that Lab's Search draws.
const SEARCH_BEFORE: usize = 120;

/// Lab's Search tab (`norsty data search SYMBOL`): the stretches most like the symbol's
/// newest one, each with its daily bars around the moment it became known (`at`) and the
/// [`HORIZON`] bars after it. Prices are in the money of that moment: splits after it are
/// undone on the later bars, so a split never looks like a move.
pub fn search_view(symbol: &str, k: usize) -> anyhow::Result<Value> {
    let args = Args {
        what: "similar".to_owned(),
        symbol: Some(symbol.to_owned()),
        as_of: None,
        k,
        mode: "hybrid".to_owned(),
        exact: false,
    };
    // A fresh store (the demo the Terminal unpacks) has no index yet: build it once here, or
    // the tab finds nothing like anything.
    if index()?.count()? == 0 {
        build_index()?;
    }
    let mut out = similar(&args)?;
    let mut windows: Vec<Value> = Vec::new();
    let query = json!({ "symbol": out["symbol"], "date": out["as_of"], "query": true });
    let hits = out["hits"].as_array().cloned().unwrap_or_default();
    for hit in std::iter::once(query).chain(hits) {
        let (Some(sym), Some(day)) = (hit["symbol"].as_str(), hit["date"].as_str()) else {
            continue;
        };
        let Ok((data, _)) = crate::backtest_cmd::load(sym, None) else { continue };
        let day: jiff::civil::Date = day.parse()?;
        let end = day.to_zoned_datetime(jiff::tz::TimeZone::UTC)?.timestamp().as_second() + 86_399;
        let Some(at) = data.times.iter().rposition(|t| *t <= end) else { continue };
        let from = at.saturating_sub(SEARCH_BEFORE);
        let to = (at + HORIZON).min(data.bars.len() - 1);
        let factor = |i: usize| -> f64 {
            let mut f = 1.0;
            for s in &data.splits {
                if s.ratio <= 0.0 {
                    continue;
                }
                if s.bar > i && s.bar <= at {
                    f *= s.ratio;
                } else if s.bar <= i && s.bar > at {
                    f /= s.ratio;
                }
            }
            f
        };
        let mut w = hit.clone();
        let pick = |get: fn(&norsty_pnf::Bar) -> f64| -> Vec<f64> {
            (from..=to).map(|i| get(&data.bars[i]) / factor(i)).collect()
        };
        w["t"] = json!(data.times[from..=to]);
        w["o"] = json!(pick(|b| b.open));
        w["h"] = json!(pick(|b| b.high));
        w["l"] = json!(pick(|b| b.low));
        w["c"] = json!(pick(|b| b.close));
        w["at"] = json!(at - from);
        windows.push(w);
    }
    out["windows"] = json!(windows);
    out["horizon_bars"] = json!(HORIZON);
    Ok(out)
}
