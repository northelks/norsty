//! A ticker field that adds only tickers that exist (2026-12-01): what is typed is searched
//! in Alpaca's list of tradable US equities (`data.assets`, kept a day), the hits
//! show under the field, and a click or Enter on a hit is the only way to add one.

use std::rc::Rc;

use gpui::{AnyElement, Context, SharedString, div, prelude::*, px};
use norsty_ui::theme::{self as t, num};

use norsty_proto::methods::DataAssets;
use norsty_proto::params::Assets;

use super::page::Page;

/// What a pick does with the chosen ticker.
pub type OnPick = Rc<dyn Fn(&mut Page, String, &mut Context<Page>)>;

/// The field `key` (its text in `strs[key]`) with the hits of its search under it (asked as
/// the job `job`, its last query in `strs[asked]`).
pub fn ticker_search(
    p: &mut Page,
    key: &'static str,
    job: &'static str,
    asked: &'static str,
    placeholder: &str,
    on_pick: OnPick,
    cx: &mut Context<Page>,
) -> AnyElement {
    let field = p.input(key, placeholder, "", cx);
    let q = p.text(key).trim().to_uppercase();
    if !q.is_empty() && p.strs.get(asked).map(String::as_str) != Some(q.as_str()) && !p.busy(job) {
        p.strs.insert(asked, q.clone());
        p.fetch::<DataAssets>(job, &Assets { query: q.clone(), limit: Some(8) }, cx);
    }
    let hits: Vec<(String, String)> = if q.is_empty() {
        Vec::new()
    } else {
        p.read::<norsty_proto::data::Assets>(job)
            .map(|assets| {
                assets
                    .items
                    .iter()
                    .map(|a| (a.symbol.clone(), a.name.clone().unwrap_or_default()))
                    .collect()
            })
            .unwrap_or_default()
    };
    // Enter takes the first hit, and only a hit.
    if p.strs.get("submitted_by").map(String::as_str) == Some(key) {
        p.strs.remove("submitted_by");
        p.flags.remove("submitted");
        if let Some((s, _)) = hits.first().cloned() {
            clear(p, key, cx);
            on_pick(p, s, cx);
        }
    }
    let busy = p.busy(job);
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(field)
        .when(!q.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(t::c(0.14))
                    .bg(t::bg1())
                    .when(hits.is_empty(), |d| {
                        d.child(div().px(px(6.)).py(px(3.)).child(num(
                            if busy { "searching…" } else { "no such ticker" },
                            10.5,
                            t::faint(),
                        )))
                    })
                    .children(hits.into_iter().enumerate().map(|(i, (s, name))| {
                        let on_pick = on_pick.clone();
                        let s2 = s.clone();
                        div()
                            .id(SharedString::from(format!("{key}-hit-{i}")))
                            .flex()
                            .gap(px(6.))
                            .px(px(6.))
                            .py(px(2.))
                            .cursor_pointer()
                            .when(i == 0, |d| d.bg(t::c(0.06)))
                            .hover(|d| d.bg(t::alpha(t::acc(), 0.16)))
                            .child(div().w(px(52.)).flex_shrink_0().child(num(
                                s,
                                11.5,
                                t::acc_hi(),
                            )))
                            .child(div().min_w(px(0.)).overflow_hidden().child(num(
                                name,
                                10.0,
                                t::text_a(0.6),
                            )))
                            .on_click(cx.listener(move |p, _, _, cx| {
                                clear(p, key, cx);
                                on_pick(p, s2.clone(), cx);
                            }))
                    })),
            )
        })
        .into_any_element()
}

fn clear(p: &mut Page, key: &'static str, cx: &mut Context<Page>) {
    if let Some(i) = p.inputs.get(key) {
        i.update(cx, |i, cx| i.set_text("", cx));
    }
    p.strs.insert(key, String::new());
    cx.notify();
}
