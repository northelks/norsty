//! Similar P&F stretches (Qdrant Edge, the `pnf_shapes` collection): the index of every
//! symbol's 1% x 3 token windows, each known when its next column starts, and the search
//! the Research tools draw. An outcome shows only when it was known by the query's moment.

use std::path::Path;
use std::time::Instant;

use norsty_pnf::patterns::{self, Event, Rules};
use norsty_pnf::sequence::{Sequence, WINDOW, shape, words};
use norsty_pnf::{Method, ScaleKind};
use norsty_search::vindex::{Search, VPoint, VectorIndex, open_dim, point_id};
use serde_json::{Map, Value, json};

use crate::Api;

/// Bars after a stretch became known over which its outcome is measured.
pub const HORIZON: usize = 20;
const COLLECTION: &str = "pnf_shapes";

impl Api {
    /// The Search tool: the stretches most like a symbol's newest one, each with its daily
    /// bars around the moment it became known and the [`HORIZON`] bars after it. Builds the
    /// index on a store that has none yet (the demo the Terminal unpacks).
    pub fn search(&self, symbol: &str, k: usize) -> anyhow::Result<norsty_proto::research::Search> {
        Ok(serde_json::from_value(search_view(self.data(), symbol, k)?)?)
    }

    /// The `k` stretches of other symbols most like `symbol`'s newest finished one by
    /// `as_of_ms`, each with what followed it only if that was known by then. Empty when
    /// the store has no shape index or the symbol no finished stretch: analogues are
    /// context, never a condition.
    pub fn analogues(
        &self,
        symbol: &str,
        as_of_ms: i64,
        k: usize,
    ) -> anyhow::Result<Vec<norsty_proto::research::Analogue>> {
        self.analogues_with(symbol, as_of_ms, k, &[], &[])
    }

    /// [`Api::analogues`] steered by what the auditor learnt (plan Q3): near the symbol's
    /// stretch, on the side of the stretches whose theses were confirmed against those whose
    /// theses failed, audited by `as_of_ms` and made before the held-out period. Plain
    /// analogues when there is not yet one of each.
    pub fn analogues_learnt(
        &self,
        symbol: &str,
        as_of_ms: i64,
        k: usize,
    ) -> anyhow::Result<Vec<norsty_proto::research::Analogue>> {
        let store = norsty_data::Store::open(self.data())?;
        let (mut liked, mut disliked) = (Vec::new(), Vec::new());
        let theses =
            norsty_programs::Store::open(&crate::paths::programs(self.data()))?.theses()?;
        for thesis in theses {
            let audited = thesis.audited_ms.is_some_and(|t| t <= as_of_ms);
            if !audited || thesis.held_out {
                continue;
            }
            let Ok((g, events, closes, times)) = sequence(&store, &thesis.symbol) else { continue };
            let made = thesis.made_ms.div_euclid(1000);
            let Some(point) = points(&thesis.symbol, &g, &events, &closes, &times)
                .into_iter()
                .rfind(|p| p.known_at <= made)
            else {
                continue;
            };
            match thesis.status {
                norsty_programs::theses::Status::Confirmed => liked.push(point.id),
                norsty_programs::theses::Status::Invalidated => disliked.push(point.id),
                norsty_programs::theses::Status::Pending => {}
            }
        }
        self.analogues_with(symbol, as_of_ms, k, &liked, &disliked)
    }

    fn analogues_with(
        &self,
        symbol: &str,
        as_of_ms: i64,
        k: usize,
        liked: &[u64],
        disliked: &[u64],
    ) -> anyhow::Result<Vec<norsty_proto::research::Analogue>> {
        let data = self.data();
        let ix = index(data)?;
        if ix.count()? == 0 {
            return Ok(Vec::new());
        }
        let store = norsty_data::Store::open(data)?;
        let sym = symbol.to_uppercase();
        let Ok((g, events, closes, times)) = sequence(&store, &sym) else {
            return Ok(Vec::new());
        };
        let as_of = as_of_ms.div_euclid(1000);
        let points = points(&sym, &g, &events, &closes, &times);
        let Some(query) = points.iter().rev().find(|p| p.known_at <= as_of) else {
            return Ok(Vec::new());
        };
        // A wider pool than asked: ties at the cut come back in any order, so the cut is made
        // here, after a stable sort.
        let mut search = query_of(query, "hybrid", k * 3, false);
        search.as_of = as_of;
        if !liked.is_empty() && !disliked.is_empty() {
            // Discovery on the shapes: the words side stays out of it.
            search.text = None;
            search.like = liked.to_vec();
            search.unlike = disliked.to_vec();
        }
        let mut out = Vec::new();
        for hit in ix.search(&search)? {
            let (Some(other), Some(column)) =
                (hit.payload["symbol"].as_str(), hit.payload["column"].as_u64())
            else {
                continue;
            };
            let Ok((other_sequence, _, _, _)) = sequence(&store, other) else { continue };
            let column = usize::try_from(column)?;
            let Some(window) =
                other_sequence.tokens.get((column + 1).saturating_sub(WINDOW)..=column)
            else {
                continue;
            };
            out.push(norsty_proto::research::Analogue {
                symbol: other.to_owned(),
                date: hit.payload["date"].as_str().unwrap_or_default().to_owned(),
                score: f64::from(hit.score),
                tokens: window.iter().map(norsty_pnf::sequence::Token::text).collect(),
                return_fraction: hit.payload.get("ret").and_then(Value::as_f64),
            });
        }
        // Equal scores come back in any order: a stable one keeps a prompt that shows them
        // the same from run to run, so its cached answer replays.
        out.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.symbol.cmp(&b.symbol))
                .then_with(|| a.date.cmp(&b.date))
        });
        out.truncate(k);
        Ok(out)
    }
}

/// The index of P&F shapes under a store.
pub fn index(data: &Path) -> anyhow::Result<Box<dyn VectorIndex>> {
    Ok(open_dim(&data.join("vectors"), COLLECTION, WINDOW * 3)?)
}

/// A symbol's sequence on the daily 1% x 3 close chart, its closes and bar times.
pub fn sequence(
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
pub fn label(events: &[Event], k: usize) -> String {
    events.iter().rev().find(|e| e.column == k).map_or_else(
        || "none".to_owned(),
        |e| {
            let debug = format!("{:?}", e.pattern);
            let name = debug.split([' ', '{']).next().unwrap_or_default().to_owned();
            format!("{name} {:?}", e.side)
        },
    )
}

pub fn points(
    sym: &str,
    g: &Sequence,
    events: &[Event],
    closes: &[f64],
    times: &[i64],
) -> Vec<VPoint> {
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

/// The store's universe of symbols.
pub fn universe(data: &Path) -> anyhow::Result<Vec<String>> {
    let layout = norsty_ingest::layout::Layout::new(data);
    Ok(norsty_ingest::meta::universe(&layout)?)
}

/// Indexes every stretch of every symbol of the universe.
pub fn build_index(data: &Path) -> anyhow::Result<Value> {
    let store = norsty_data::Store::open(data)?;
    let ix = index(data)?;
    let t0 = Instant::now();
    let (mut n, mut symbols) = (0usize, 0usize);
    for sym in universe(data)? {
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

pub fn date(t: i64) -> String {
    jiff::Timestamp::from_second(t)
        .map(|ts| ts.to_zoned_datetime(jiff::tz::TimeZone::UTC).date().to_string())
        .unwrap_or_default()
}

pub fn query_of(p: &VPoint, mode: &str, k: usize, exact: bool) -> Search {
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

/// What [`similar`] looks for.
#[derive(Debug, Clone)]
pub struct Similar {
    pub symbol: String,
    /// The moment (YYYY-MM-DD); the newest finished stretch by then. Now when none.
    pub as_of: Option<String>,
    pub k: usize,
    /// dense | sparse | hybrid
    pub mode: String,
    /// Exact search instead of HNSW.
    pub exact: bool,
}

/// The stretches most like a symbol's newest finished one by `as_of`, from other symbols,
/// each with what followed it as known by then.
pub fn similar(data: &Path, args: &Similar) -> anyhow::Result<Value> {
    let sym = args.symbol.to_uppercase();
    anyhow::ensure!(!sym.is_empty(), "norsty shapes similar SYMBOL");
    let store = norsty_data::Store::open(data)?;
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
    let hits = index(data)?.search(&query_of(q, &args.mode, args.k, args.exact))?;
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

/// Bars before a hit that the Search tool draws.
const SEARCH_BEFORE: usize = 120;

/// The Search tool (`norsty data search SYMBOL`): the stretches most like the symbol's
/// newest one, each with its daily bars around the moment it became known (`at`) and the
/// [`HORIZON`] bars after it. Prices are in the money of that moment: splits after it are
/// undone on the later bars, so a split never looks like a move.
fn search_view(data: &Path, symbol: &str, k: usize) -> anyhow::Result<Value> {
    let args = Similar {
        symbol: symbol.to_owned(),
        as_of: None,
        k,
        mode: "hybrid".to_owned(),
        exact: false,
    };
    // A fresh store (the demo the Terminal unpacks) has no index yet: build it once here, or
    // the tab finds nothing like anything.
    if index(data)?.count()? == 0 {
        build_index(data)?;
    }
    let mut out = similar(data, &args)?;
    let mut windows: Vec<Value> = Vec::new();
    let query = json!({ "symbol": out["symbol"], "date": out["as_of"], "query": true });
    let hits = out["hits"].as_array().cloned().unwrap_or_default();
    for hit in std::iter::once(query).chain(hits) {
        let (Some(sym), Some(day)) = (hit["symbol"].as_str(), hit["date"].as_str()) else {
            continue;
        };
        let Ok(series) = crate::bars::load(data, sym, None) else { continue };
        let day: jiff::civil::Date = day.parse()?;
        let end = day.to_zoned_datetime(jiff::tz::TimeZone::UTC)?.timestamp().as_second() + 86_399;
        let Some(at) = series.times.iter().rposition(|t| *t <= end) else { continue };
        let from = at.saturating_sub(SEARCH_BEFORE);
        let to = (at + HORIZON).min(series.bars.len() - 1);
        let factor = |i: usize| -> f64 {
            let mut f = 1.0;
            for s in &series.splits {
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
            (from..=to).map(|i| get(&series.bars[i]) / factor(i)).collect()
        };
        w["t"] = json!(series.times[from..=to]);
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
