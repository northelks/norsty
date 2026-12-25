//! What the store holds: every ticker by size, and one ticker's sets with their months. A
//! year goes with its button, a set whole with its own.

use std::collections::{BTreeMap, BTreeSet};

use gpui::{AnyElement, Context, Hsla, SharedString, div, prelude::*, px};
use norsty_proto::data::{DataSet, Listing, Removed};
use norsty_proto::methods::{DataList, DataRemove};
use norsty_proto::params::{self, DataKind, Span};
use norsty_ui::list::{cell, col, list, rest, row};
use norsty_ui::overlay::ToastKind;
use norsty_ui::theme::{self as t, big, num};
use norsty_ui::{btn, card, heading};

use super::super::page::Page;
use super::KINDS;
use crate::shell;

/// The symbol of a set that holds every ticker in one file (the daily bars).
const SHARED: &str = "*";
/// Tickers shown at once; the field above finds the others.
const SHOWN: usize = 100;

fn colour(kind: DataKind) -> Hsla {
    match kind {
        DataKind::Bars => t::acc_hi(),
        DataKind::News => t::info(),
        DataKind::Company => t::up_c(),
    }
}

/// "bars 1m", "news".
fn name(set: &DataSet) -> String {
    format!("{} {}", set.kind, set.timeframe).trim().to_owned()
}

/// Sets by a key: the bytes and what `other` says of each.
fn sums(
    sets: &[DataSet],
    key: fn(&DataSet) -> String,
    other: fn(&DataSet) -> String,
) -> Vec<(String, u64, BTreeSet<String>)> {
    let mut found: BTreeMap<String, (u64, BTreeSet<String>)> = BTreeMap::new();
    for set in sets {
        let entry = found.entry(key(set)).or_default();
        entry.0 += set.bytes;
        entry.1.insert(other(set));
    }
    let mut all: Vec<_> = found.into_iter().map(|(k, (bytes, of))| (k, bytes, of)).collect();
    all.sort_by_key(|(_, bytes, _)| std::cmp::Reverse(*bytes));
    all
}

/// Asks, then removes `span` from the store.
fn remove_button(
    id: String,
    label: &str,
    what: String,
    span: Span,
    busy: bool,
    cx: &Context<Page>,
) -> impl IntoElement + use<> {
    btn(SharedString::from(id), label.to_owned()).small().ghost().disabled(busy).on_click(
        cx.listener(move |_, _, w, cx| {
            let (span, page) = (span.clone(), cx.entity().downgrade());
            let title = format!("Delete {what}?");
            let hint = "It goes from the local store; download it again any time.";
            shell::confirm(cx, w, &title, hint, "Delete", true, move |_, cx| {
                if let Err(e) = page.update(cx, |p, cx| p.fetch::<DataRemove>("rm", &span, cx)) {
                    eprintln!("data: the page is gone: {e}");
                }
            });
        }),
    )
}

/// One set: its size and a row a year, a filled cell a month it has.
fn set_card(symbol: &str, set: &DataSet, busy: bool, cx: &Context<Page>) -> Option<AnyElement> {
    let kind = KINDS.into_iter().find(|k| k.name() == set.kind)?;
    let c = colour(kind);
    let what = format!("{symbol} {}", name(set));
    let span = |from: Option<String>, to: Option<String>| Span {
        kind,
        symbol: symbol.to_owned(),
        timeframe: (kind == DataKind::Bars).then(|| set.timeframe.clone()),
        from,
        to,
    };
    let months: BTreeSet<&str> = set.months.iter().flatten().map(String::as_str).collect();
    let years: BTreeSet<&str> = months.iter().filter_map(|m| Some(m.split_once('-')?.0)).collect();
    let head = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(num(name(set), 12.0, c))
        .child(num(t::bytes(set.bytes), 11.0, t::text()))
        .child(div().flex_1())
        .child(remove_button(
            format!("rm-{what}"),
            "Delete the set",
            what.clone(),
            span(None, None),
            busy,
            cx,
        ));
    let rows = years.into_iter().map(|year| {
        let cells = (1..=12).map(|month| {
            let has = months.contains(format!("{year}-{month:02}").as_str());
            div().w(px(20.)).h(px(12.)).bg(if has { t::alpha(c, 0.4) } else { t::c(0.05) })
        });
        div()
            .flex()
            .items_center()
            .gap(px(3.))
            .child(div().w(px(44.)).child(num(year.to_owned(), 10.5, t::dim())))
            .children(cells)
            .child(remove_button(
                format!("rm-{what}-{year}"),
                "Delete",
                format!("{what} of {year}"),
                span(Some(format!("{year}-01")), Some(format!("{year}-12"))),
                busy,
                cx,
            ))
    });
    Some(card(c).child(head).children(rows).into_any_element())
}

/// The sets of the ticker that is open.
fn one(p: &mut Page, symbol: &str, cx: &mut Context<Page>) -> AnyElement {
    let answer = p.read::<Listing>("stored-one");
    if answer.as_ref().is_some_and(|l| l.symbol.as_deref() != Some(symbol)) {
        // The answer for the ticker picked before.
        p.forget("stored-one");
    }
    let asked = params::Listing { symbol: Some(symbol.to_owned()) };
    p.fetch_once::<DataList>("stored-one", &asked, cx);
    let busy = p.busy("rm");
    let sets = p.read::<Listing>("stored-one");
    let cards: Vec<AnyElement> = sets
        .iter()
        .flat_map(|l| &l.sets)
        .filter_map(|set| set_card(symbol, set, busy, cx))
        .collect();
    let word = match (&sets, p.failed("stored-one")) {
        (Some(_), _) => symbol.to_owned(),
        (None, Some(error)) => format!("{symbol}: {error}"),
        (None, None) => format!("{symbol}: reading…"),
    };
    div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(num(word, 14.0, t::acc_hi()))
        .children(cards)
        .into_any_element()
}

fn removed(p: &mut Page, cx: &mut Context<Page>) {
    let Some(answer) = p.take::<Removed>("rm") else { return };
    match answer {
        Ok(v) => {
            let what = format!("{} {} {} · {} removed", v.symbol, v.kind, v.timeframe, v.removed);
            shell::toast(cx, "Removed", &what, ToastKind::Ok);
        }
        Err(e) => shell::toast(cx, "Not removed", &e, ToastKind::Important),
    }
    p.forget("stored");
    p.forget("stored-one");
}

pub(super) fn stored(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    removed(p, cx);
    let find = p.input("st-sym", "Find a ticker…", "", cx);
    p.fetch_once::<DataList>("stored", &params::Listing::default(), cx);
    let Some(all) = p.read::<Listing>("stored") else {
        let word = p.failed("stored").unwrap_or("reading the store…").to_owned();
        return norsty_ui::waiting(word).into_any_element();
    };
    let typed = p.text("st-sym").trim().to_uppercase();
    let open = p.text("st-open");
    let words = |of: BTreeSet<String>| of.into_iter().collect::<Vec<_>>().join(" · ");
    let kinds = sums(&all.sets, name, |set| set.symbol.clone());
    let symbols = sums(&all.sets, |set| set.symbol.clone(), name);
    let count = symbols.iter().filter(|(symbol, _, _)| symbol != SHARED).count();
    let rows = symbols
        .into_iter()
        .filter(|(symbol, _, _)| symbol != SHARED && symbol.starts_with(&typed))
        .take(SHOWN)
        .enumerate()
        .map(|(i, (symbol, bytes, of))| {
            let on = symbol == open;
            row([
                cell(symbol.clone(), if on { t::acc_hi() } else { t::text() }),
                cell(t::bytes(bytes), t::dim()),
                cell(words(of), t::faint()),
            ])
            .picked(on)
            .on_click(
                ("stored", i),
                cx.listener(move |p, _, _, cx| {
                    let next = if on { String::new() } else { symbol.clone() };
                    p.strs.insert("st-open", next);
                    cx.notify();
                }),
            )
        });
    let tickers = list(&[col("ticker", 80.), col("size", 80.), rest("sets")], rows);
    let head = div()
        .flex()
        .items_end()
        .gap(px(16.))
        .child(big(t::bytes(all.bytes), 24.0, t::text()))
        .child(num(format!("{count} tickers · {}", all.root), 11.0, t::dim()))
        .child(div().flex_1())
        .child(btn("st-refresh", "Refresh").small().on_click(cx.listener(|p, _, _, cx| {
            p.forget("stored");
            p.forget("stored-one");
            cx.notify();
        })));
    let cards = kinds.into_iter().map(|(kind, bytes, of)| {
        let tickers = if of.contains(SHARED) {
            "every ticker".to_owned()
        } else {
            format!("{} tickers", of.len())
        };
        card(t::acc())
            .w(px(150.))
            .child(num(kind, 10.5, t::dim()))
            .child(num(t::bytes(bytes), 15.0, t::text()))
            .child(num(tickers, 10.0, t::faint()))
    });
    let detail = (!open.is_empty()).then(|| one(p, &open, cx));
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(heading("The local store"))
        .child(head)
        .child(div().flex().flex_wrap().gap(px(10.)).children(cards))
        .child(div().w(px(220.)).child(find))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(20.))
                .child(div().w(px(480.)).flex_shrink_0().child(tickers))
                .children(detail),
        )
        .into_any_element()
}
