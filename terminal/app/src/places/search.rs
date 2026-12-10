//! Lab's Search tab (plan L10): the open symbol's newest P&F stretch and the past stretches
//! most like it (Qdrant Edge, `norsty data search SYMBOL`), a grid of small P&F charts, each
//! ending its known part at the moment the stretch became known; the columns of what came
//! after are lit, with the move over the horizon. An outcome shows only when it was known.

use std::rc::Rc;

use gpui::{AnyElement, Context, div, prelude::*, px, relative};
use nt_charts::{PnfOpts, PnfSnap};
use nt_kit::theme::{self as t, cap, num};
use serde_json::Value;

use super::page::Page;

/// The cells of a row of the grid of hits.
const ACROSS: usize = 4;

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().into_iter().flatten().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

fn bars_of(w: &Value) -> Vec<nt_data::Bar> {
    let t: Vec<i64> = w["t"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
    let (o, h, l, c) = (floats(&w["o"]), floats(&w["h"]), floats(&w["l"]), floats(&w["c"]));
    (0..t.len().min(c.len()))
        .map(|i| nt_data::Bar {
            t: t[i],
            o: o.get(i).copied().unwrap_or(c[i]),
            h: h.get(i).copied().unwrap_or(c[i]),
            l: l.get(i).copied().unwrap_or(c[i]),
            c: c[i],
            v: 0.0,
        })
        .collect()
}

fn cell(w: &Value, horizon: &Value, max_cell: f32) -> gpui::Div {
    let bars = Rc::new(bars_of(w));
    let at = w["at"].as_u64().unwrap_or(0) as usize;
    let is_query = w["query"].as_bool() == Some(true);
    // The columns after the moment are lit: what followed the stretch.
    let highlight = match (bars.get(at + 1), bars.last()) {
        (Some(a), Some(z)) => Some((a.t, z.t)),
        _ => None,
    };
    let po = PnfOpts {
        box_size: 1.0,
        reversal: 3,
        method: norsty_pnf::Method::Close,
        scale: norsty_pnf::ScaleKind::Pct,
        analysis: false,
        axis: false,
        max_cell,
        ..Default::default()
    };
    let built = Rc::new(std::cell::RefCell::new(nt_charts::pnf::build(&bars, &po)));
    let snap = Rc::new(PnfSnap {
        bars: bars.clone(),
        px: bars.get(at).map_or(0.0, |b| b.c),
        highlight,
        ..Default::default()
    });
    let after = if is_query {
        ("now: what follows is not known".to_owned(), t::acc_hi())
    } else {
        match w["ret"].as_f64() {
            Some(r) => (
                format!("{:+.1}% in {horizon} bars", r * 100.0),
                if r >= 0.0 { t::up_c() } else { t::down_c() },
            ),
            None => ("after: not known by now".to_owned(), t::dim()),
        }
    };
    div()
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .flex()
        .flex_col()
        .p(px(6.))
        .border_1()
        .border_color(if is_query { t::alpha(t::acc_hi(), 0.5) } else { t::c(0.08) })
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(num(w["symbol"].as_str().unwrap_or("").to_owned(), 12.0, t::text()))
                .child(num(w["date"].as_str().unwrap_or("").to_owned(), 11.0, t::dim()))
                .child(div().flex_1())
                .child(num(after.0, 11.0, after.1)),
        )
        .child(div().flex_1().flex().child(nt_charts::pnf(snap, built, Rc::new(po), Rc::default())))
}

pub fn search(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let sym = p.h(cx).symbol.clone();
    if p.strs.get("search_for") != Some(&sym) && !p.busy("search") {
        p.strs.insert("search_for", sym.clone());
        p.data.remove("search");
        p.fetch("search", vec!["search".into(), sym.clone()], cx);
    }
    if let Some(e) = p.failed("search") {
        return cap(e.to_string(), 11.0, t::down_c()).into_any_element();
    }
    let Some(v) = p.got("search") else {
        return cap(format!("searching stretches like {sym}'s newest…"), 11.0, t::dim())
            .into_any_element();
    };
    let windows = v["windows"].as_array().cloned().unwrap_or_default();
    let horizon = v["horizon_bars"].clone();
    let mean = v["mean_ret_known"]
        .as_f64()
        .map_or_else(|| "-".to_owned(), |m| format!("{:+.2}%", m * 100.0));
    let (query, hits) = match windows.split_first() {
        Some((q, rest)) => (Some(q), rest),
        None => (None, &[][..]),
    };
    let grid: gpui::Div = if hits.is_empty() {
        div().flex_1().flex().items_center().justify_center().child(cap(
            "nothing like it in the index yet",
            11.0,
            t::dim(),
        ))
    } else {
        div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(8.)).children(
            hits.chunks(ACROSS).map(|chunk| {
                let mut row = div().flex_1().min_h(px(150.)).flex().gap(px(8.));
                for w in chunk {
                    row = row.child(cell(w, &horizon, 14.0));
                }
                for _ in chunk.len()..ACROSS {
                    row = row.child(div().flex_1());
                }
                row
            }),
        )
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(cap(
            format!(
                "{} STRETCHES LIKE {sym}'S NEWEST ({}) · {} SEARCH · MEAN MOVE AFTER, WHERE KNOWN: {mean} · THE LIT COLUMNS ARE WHAT CAME AFTER",
                hits.len(),
                v["as_of"].as_str().unwrap_or(""),
                v["mode"].as_str().unwrap_or("").to_uppercase(),
            ),
            9.5,
            t::dim(),
        ))
        .child(num(
            format!(
                "the stretch as tokens: {}",
                v["query"].as_str().unwrap_or("").split_whitespace().take(16).collect::<Vec<_>>().join(" ")
            ),
            10.5,
            t::faint(),
        ))
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .gap(px(12.))
                .children(query.map(|q| {
                    div().w(relative(0.22)).flex_shrink_0().flex().child(cell(q, &horizon, 30.0))
                }))
                .child(grid),
        )
        .into_any_element()
}
