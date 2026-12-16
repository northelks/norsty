//! The collection of P&F events (plan Q1): every basic signal of every symbol's 1% x 3 daily
//! chart, a point in Qdrant Edge with what was known of it at its bar: the pattern and side,
//! its stance against the main 45° line, how often its level held, whether it was minor, the
//! best reward:risk of the counts open its way, the strength of the line standing, the
//! symbol's record as a counter, and what followed twenty bars on (known only from then).
//! Event studies are queries over it, honest in time: nothing known after `as_of` answers.

use std::path::Path;

use norsty_pnf::counts::{self, record_at};
use norsty_pnf::patterns::{self, Event, Rules, Side, control, is_basic};
use norsty_pnf::sequence::{Sequence, WINDOW, shape};
use norsty_pnf::trendlines::{self, Stance, main_lines, strongest_at};
use norsty_pnf::{Method, ScaleKind, Series};
use norsty_search::vindex::{VPoint, VQuery, VectorIndex, open_dim, point_id};
use serde_json::{Map, Value, json};

use norsty_proto::research::{EventStudy as Study, EventStudyFound as Found};

use crate::Api;
use crate::shapes::{HORIZON, sequence, universe};

const COLLECTION: &str = "pnf_events";

/// The points of one symbol's events.
#[must_use]
pub fn points(symbol: &str, closes: &[f64], times: &[i64]) -> Vec<VPoint> {
    let series = Series { close: closes, high: None, low: None, open: None };
    let Ok(chart) = norsty_pnf::build(series, 1.0, 3, Method::Close, ScaleKind::Pct) else {
        return Vec::new();
    };
    let rules = Rules::default();
    let events = patterns::find(&chart, &rules);
    let mains = main_lines(&chart, &events);
    let internals = trendlines::internal_lines(&chart, &mains);
    let all_counts = counts::find(&chart, &events);
    let tokens = Sequence::of(&chart).tokens;
    let mut out = Vec::new();
    for event in events.iter().filter(|e| is_basic(e.pattern)) {
        let Some(&known_at) = times.get(event.bar) else { continue };
        let mut p = Map::new();
        p.insert("symbol".into(), json!(symbol));
        p.insert("pattern".into(), json!(pattern_name(event)));
        p.insert("side".into(), json!(side_name(event.side)));
        p.insert(
            "stance".into(),
            json!(trendlines::stance(event, &mains).map_or("none", stance_name)),
        );
        p.insert("held".into(), json!(control(&chart, &events, event).held));
        p.insert("minor".into(), json!(event.is_minor()));
        p.insert("price".into(), json!(chart.scale.price(event.level)));
        p.insert("bar".into(), json!(event.bar));
        let best = all_counts
            .iter()
            .filter(|c| c.side == event.side && c.open_at(event.bar))
            .map(|c| c.reward_to_risk(&chart.scale)[0])
            .filter(|r| r.is_finite())
            .fold(None, |best: Option<f64>, r| Some(best.map_or(r, |b| b.max(r))));
        p.insert("reward_risk".into(), json!(best));
        let strength = strongest_at(&chart, &mains, &internals, event.bar).map(|(_, s)| s.score());
        p.insert("line_strength".into(), json!(strength));
        p.insert("counter_hit_rate".into(), json!(record_at(&all_counts, event.bar).hit_rate()));
        if let (Some(&then), Some(&later), Some(&at)) =
            (closes.get(event.bar), closes.get(event.bar + HORIZON), times.get(event.bar + HORIZON))
            && then > 0.0
        {
            p.insert("ret".into(), json!(later / then - 1.0));
            p.insert("ret_known_at".into(), json!(at));
        }
        let window =
            &tokens[(event.column + 1).saturating_sub(WINDOW)..=event.column.min(tokens.len() - 1)];
        out.push(VPoint {
            id: point_id(&format!("{symbol}|event|{}|{}|{}", event.bar, event.column, event.level)),
            vector: shape(window),
            known_at,
            payload: p,
        });
    }
    out
}

fn pattern_name(event: &Event) -> String {
    let debug = format!("{:?}", event.pattern);
    debug.split([' ', '{']).next().unwrap_or_default().to_lowercase()
}

const fn side_name(side: Side) -> &'static str {
    match side {
        Side::Buy => "buy",
        Side::Sell => "sell",
    }
}

const fn stance_name(stance: Stance) -> &'static str {
    match stance {
        Stance::OpenLong => "open_long",
        Stance::CloseLong => "close_long",
        Stance::OpenShort => "open_short",
        Stance::CloseShort => "close_short",
    }
}

/// The collection under a store.
pub fn index(data: &Path) -> anyhow::Result<Box<dyn VectorIndex>> {
    Ok(open_dim(&data.join("vectors"), COLLECTION, WINDOW * 3)?)
}

/// Indexes every basic signal of every symbol of the universe.
pub fn build_index(data: &Path) -> anyhow::Result<usize> {
    let store = norsty_data::Store::open(data)?;
    let ix = index(data)?;
    let mut n = 0;
    for symbol in universe(data)? {
        let Ok((_, _, closes, times)) = sequence(&store, &symbol) else { continue };
        let pts = points(&symbol, &closes, &times);
        n += pts.len();
        for chunk in pts.chunks(2000) {
            ix.upsert(chunk.to_vec())?;
        }
    }
    ix.optimize()?;
    Ok(n)
}

/// The most values a facet answers with (`vindex`'s facet limit).
const FACET_LIMIT: usize = 1000;

/// Events by symbol, counted from the events read.
fn counted_by_symbol(hits: &[Value]) -> Vec<(String, usize)> {
    let mut by_symbol: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    for p in hits {
        *by_symbol.entry(p["symbol"].as_str().unwrap_or_default().to_owned()).or_default() += 1;
    }
    by_symbol.into_iter().collect()
}

impl Api {
    /// Runs an event study over the store's events (built once when the store has none).
    pub fn event_study(&self, study: &Study) -> anyhow::Result<Found> {
        let data = self.data();
        let mut ix = index(data)?;
        if ix.count()? == 0 {
            // The build writes through a shard of its own: open again to see its points.
            drop(ix);
            build_index(data)?;
            ix = index(data)?;
        }
        let as_of = study.as_of_ms.map_or(i64::MAX, |ms| ms.div_euclid(1000));
        let mut query = VQuery::new(Vec::new(), as_of, 0);
        for (key, value) in
            [("pattern", &study.pattern), ("side", &study.side), ("stance", &study.stance)]
        {
            if let Some(value) = value {
                query.must.push((key.to_owned(), json!(value)));
            }
        }
        if study.major_only {
            query.must.push(("minor".to_owned(), json!(false)));
        }
        // Every point, then the index's own rules of time: the window and the conditions
        // (`admits`), and fields not yet known by the moment cut (`mask_later`). Edge's
        // query takes no limit as large as a study needs.
        let hits: Vec<Value> = ix
            .all()?
            .into_iter()
            .filter(|point| query.admits(point.known_at, &Value::Object(point.payload.clone())))
            .map(|mut point| {
                norsty_search::vindex::mask_later(&mut point.payload, as_of);
                Value::Object(point.payload)
            })
            .filter(|p| {
                study
                    .min_reward_risk
                    .is_none_or(|min| p["reward_risk"].as_f64().is_some_and(|r| r >= min))
            })
            .collect();
        let rets: Vec<(f64, bool)> =
            hits.iter().filter_map(|p| Some((p["ret"].as_f64()?, p["side"] == "sell"))).collect();
        let mean_ret = (!rets.is_empty())
            .then(|| rets.iter().map(|(r, _)| r).sum::<f64>() / rets.len() as f64);
        let hit_rate = (!rets.is_empty()).then(|| {
            rets.iter().filter(|(r, sell)| if *sell { *r < 0.0 } else { *r > 0.0 }).count() as f64
                / rets.len() as f64
        });
        let mut by_symbol = match study.min_reward_risk {
            // Edge counts by symbol itself when every condition is one it filters on; a
            // range on the reward:risk it does not, and a facet stops at its limit.
            None => {
                let facets = ix.facets(&query, "symbol")?;
                (facets.len() < FACET_LIMIT).then(|| {
                    facets
                        .into_iter()
                        .map(|(symbol, n)| (symbol.as_str().unwrap_or_default().to_owned(), n))
                        .collect::<Vec<_>>()
                })
            }
            Some(_) => None,
        }
        .unwrap_or_else(|| counted_by_symbol(&hits));
        by_symbol.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        Ok(Found { events: hits.len(), with_outcome: rets.len(), mean_ret, hit_rate, by_symbol })
    }
}
