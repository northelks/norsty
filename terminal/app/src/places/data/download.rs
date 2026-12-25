//! A download for one ticker: its bars, its news or its company, over whole months.

use gpui::{AnyElement, Context, div, prelude::*, px};
use jiff::civil::Date;
use norsty_market::time::ny_date;
use norsty_proto::data::Downloaded;
use norsty_proto::methods::DataGet;
use norsty_proto::params::{DataKind, Span};
use norsty_ui::theme::{self as t, cap, num};
use norsty_ui::{btn, chip, heading, segmented};

use super::super::page::Page;
use super::KINDS;

const TIMEFRAMES: [&str; 5] = ["1m", "5m", "15m", "1h", "1d"];
/// The spans offered, in months back from this one.
const BACK: [(&str, i32); 4] =
    [("3 months", 2), ("a year", 11), ("3 years", 35), ("10 years", 119)];

/// The month `back` months before today's, as `YYYY-MM`.
fn month(back: i32) -> String {
    let today = ny_date(crate::data::now());
    today.saturating_sub(jiff::Span::new().months(back)).strftime("%Y-%m").to_string()
}

/// Whether `text` is a month: `2026-07`.
fn is_month(text: &str) -> bool {
    text.len() == 7 && format!("{text}-01").parse::<Date>().is_ok()
}

fn told(answer: Result<std::rc::Rc<Downloaded>, String>) -> String {
    match answer {
        Ok(v) => {
            let timeframe = v.timeframe.as_deref().unwrap_or_default();
            format!("done: {} {} {timeframe} · {} rows", v.symbol, v.kind, v.rows)
        }
        Err(e) => format!("failed: {e}"),
    }
}

/// Puts `text` into the field `name`.
fn put(p: &mut Page, name: &'static str, text: &str, cx: &mut Context<Page>) {
    if let Some(input) = p.inputs.get(name) {
        input.update(cx, |i, cx| i.set_text(text.to_owned(), cx));
    }
    p.strs.insert(name, text.to_owned());
}

fn choice(p: &Page, name: &'static str, count: usize) -> usize {
    (p.num(name, 0.0) as usize).min(count - 1)
}

pub(super) fn download(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let ticker = p.input("dl-sym", "Ticker", "", cx);
    let from = p.input("dl-from", "from: 2024-01", &month(11), cx);
    let to = p.input("dl-to", "to: today", "", cx);
    if let Some(answer) = p.take::<Downloaded>("dl") {
        p.strs.insert("dl-told", told(answer));
        p.forget("stored");
        p.forget("stored-one");
    }
    let (kind_at, frame_at) = (choice(p, "kind", KINDS.len()), choice(p, "tf", TIMEFRAMES.len()));
    let (kind, timeframe) = (KINDS[kind_at], TIMEFRAMES[frame_at]);
    let dated = match kind {
        DataKind::Bars | DataKind::News => true,
        DataKind::Company => false,
    };
    let field = |name: &str| p.text(name).trim().to_owned();
    let (symbol, first, last) = (field("dl-sym").to_uppercase(), field("dl-from"), field("dl-to"));
    let good = !dated || (is_month(&first) && (last.is_empty() || is_month(&last)));
    let busy = p.busy("dl");
    let wanted = Span {
        kind,
        symbol: symbol.clone(),
        timeframe: (kind == DataKind::Bars).then(|| timeframe.to_owned()),
        from: dated.then_some(first),
        to: dated.then(|| if last.is_empty() { "now".to_owned() } else { last }),
    };
    let pick = |name: &'static str| {
        cx.listener(move |p: &mut Page, i: &usize, _, cx| {
            p.nums.insert(name, *i as f64);
            cx.notify();
        })
    };
    let what = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(div().w(px(160.)).child(ticker))
        .child(segmented("dl-kind", &KINDS.map(DataKind::name), kind_at, pick("kind")))
        .when(kind == DataKind::Bars, |d| {
            d.child(segmented("dl-tf", &TIMEFRAMES, frame_at, pick("tf"))).child(t::body(
                "strategies run on 1d, the Market draws 1m",
                10.5,
                t::faint(),
            ))
        });
    let months = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(div().w(px(160.)).child(from))
        .child(div().w(px(160.)).child(to))
        .children(BACK.iter().map(|(name, back)| {
            chip(*name, *name, false, None).on_click(cx.listener(move |p, _, _, cx| {
                put(p, "dl-from", &month(*back), cx);
                put(p, "dl-to", "", cx);
                cx.notify();
            }))
        }));
    let word = p.strs.get("dl-told").filter(|_| !busy).cloned();
    let go = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            btn("dl-go", if busy { "Downloading…" } else { "Download" })
                .primary()
                .disabled(symbol.is_empty() || !good || busy)
                .on_click(cx.listener(move |p, _, _, cx| p.fetch::<DataGet>("dl", &wanted, cx))),
        )
        .when(!good, |d| d.child(cap("a month is written 2024-01", 10.0, t::alert())))
        .children(word.map(|word| num(word, 11.0, t::dim())));
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(heading("Download for one ticker"))
        .child(what)
        .when(dated, |d| d.child(months))
        .child(go)
        .into_any_element()
}
