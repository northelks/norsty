//! Lab's Shadow tab (plan L10): the strategy's decisions in simulation against those
//! recorded live, on tracks over the same days (`norsty data shadow SYMBOL`): the
//! simulation, the shadow agent (its memory) and the Alpaca paper account's filled orders
//! (read only). A decision the other side lacks within a few days is lit; simulation
//! decisions before anything ran live are only dim, not differences.

use gpui::{AnyElement, Context, Hsla, div, prelude::*, px, relative};
use nt_kit::theme::{self as t, cap, num};
use serde_json::Value;

use super::page::Page;

fn date(ts: i64) -> String {
    let (y, m, d) = nt_data::cal::civil(nt_data::cal::ny_day(ts));
    format!("{y}-{m:02}-{d:02}")
}

/// One track: a band over the days with a mark at each decision.
fn track(
    name: &str,
    rows: &[Value],
    span: (i64, i64),
    live_from: Option<i64>,
    empty: &str,
) -> gpui::Div {
    let (from, to) = span;
    let width = (to - from).max(1) as f32;
    let band = div().relative().flex_1().h(px(34.)).bg(t::c(0.04)).children(rows.iter().map(|r| {
        let at = r["t"].as_i64().unwrap_or(from);
        let target = r["target"].as_f64().unwrap_or(0.0);
        let matched = r["matched"].as_bool() == Some(true);
        let before_live = live_from.is_none_or(|l| at < l);
        let base: Hsla = if target > 0.0 { t::up_c() } else { t::down_c() };
        let colour = if matched || before_live { t::alpha(base, 0.45) } else { base };
        div()
            .absolute()
            .top_0()
            .h_full()
            .left(relative(((at - from) as f32 / width).clamp(0.0, 0.995)))
            .w(px(4.))
            .bg(colour)
            .when(!matched && !before_live, |d| d.border_1().border_color(t::acc_hi()))
    }));
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().w(px(110.)).child(cap(name.to_uppercase(), 10.0, t::text())))
                .child(band),
        )
        .when(rows.is_empty(), |d| {
            d.child(div().pl(px(120.)).child(cap(empty.to_owned(), 9.5, t::faint())))
        })
}

fn list(name: &str, rows: &[Value], live_from: Option<i64>) -> impl Iterator<Item = gpui::Div> {
    let name = name.to_owned();
    rows.iter()
        .map(move |r| {
            let at = r["t"].as_i64().unwrap_or(0);
            let matched = r["matched"].as_bool() == Some(true);
            let before_live = live_from.is_none_or(|l| at < l);
            let status = if matched {
                "the same on the other side"
            } else if before_live {
                "before anything ran live"
            } else {
                "DIFFERS: the other side has no such decision"
            };
            let price = r["price"].as_f64().map(|p| format!(" at {p:.2}")).unwrap_or_default();
            num(
                format!(
                    "{} · {name} · {:.0}%{price} · {status}",
                    date(at),
                    r["target"].as_f64().unwrap_or(0.0) * 100.0
                ),
                11.0,
                if !matched && !before_live { t::acc_hi() } else { t::dim() },
            )
        })
        .collect::<Vec<_>>()
        .into_iter()
}

pub fn shadow(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let sym = p.h(cx).symbol.clone();
    if p.strs.get("shadow_for") != Some(&sym) && !p.busy("shadow") {
        p.strs.insert("shadow_for", sym.clone());
        p.data.remove("shadow");
        p.fetch("shadow", vec!["shadow".into(), sym.clone()], cx);
    }
    if let Some(e) = p.failed("shadow") {
        return cap(e.to_string(), 11.0, t::down_c()).into_any_element();
    }
    let Some(v) = p.got("shadow") else {
        return cap(format!("reading {sym}'s tracks…"), 11.0, t::dim()).into_any_element();
    };
    let rows = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let (sim, shadow, paper) = (rows("sim"), rows("shadow"), rows("paper"));
    let span = (v["from"].as_i64().unwrap_or(0), v["to"].as_i64().unwrap_or(0));
    let live_from = v["live_started"].as_i64();
    let differs = sim
        .iter()
        .chain(&shadow)
        .chain(&paper)
        .filter(|r| {
            r["matched"].as_bool() != Some(true)
                && live_from.is_some_and(|l| r["t"].as_i64().unwrap_or(0) >= l)
        })
        .count();
    let strategy = v["strategy"].as_str().unwrap_or("").to_owned();
    let start_hint = format!("no shadow run on {sym}: norsty run shadow {sym}");
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(cap(
            format!(
                "{strategy} on {sym} · {} to {} · {} · a decision counts as the same within {} days",
                date(span.0),
                date(span.1),
                match live_from {
                    Some(l) => format!("live since {} · {differs} differences", date(l)),
                    None => "nothing ran live yet: the tracks below the simulation are empty".to_owned(),
                },
                v["slack_days"]
            ),
            9.5,
            if differs > 0 { t::acc_hi() } else { t::dim() },
        ))
        .child(track("simulation", &sim, span, live_from, "no decision in these days"))
        .child(track("shadow agent", &shadow, span, live_from, &start_hint))
        .child(track(
            "paper",
            &paper,
            span,
            live_from,
            v["paper_note"].as_str().unwrap_or("no filled order on the paper account"),
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(list("simulation", &sim, live_from))
                .children(list("shadow agent", &shadow, live_from))
                .children(list("paper", &paper, live_from)),
        )
        .into_any_element()
}
