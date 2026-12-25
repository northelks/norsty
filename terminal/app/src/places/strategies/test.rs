//! Test: a run on history beside its group and its decisions one by one, each stock with its
//! number and the reason it was taken or left; under it what paper trading made of the
//! strategy and what its tries are worth together. A run can be kept, to set the next beside it.

use gpui::{AnyElement, Context, div, prelude::*, px};
use norsty_proto::strategies::{
    Cause, Choice, Decided, Fill, Metrics, NOT_ASKED, Run, StrategyRow, Tested,
};
use norsty_ui::charts;
use norsty_ui::list::{cell, col, list, rest, row};
use norsty_ui::theme::{self as t, cap, num};
use norsty_ui::{Icon, btn, icon, section};

use super::super::page::{Page, scroll};
use super::{Ask, key, run};

/// Stocks shown that the strategy looked at and left.
const LEFT_SHOWN: usize = 15;

/// What a decision led to: the fills after its close up to the close of the next one.
fn fills_of(run: &Run, at: usize) -> Vec<&Fill> {
    let Some(decided) = run.decisions.get(at) else { return Vec::new() };
    let until = run.decisions.get(at + 1).map_or(usize::MAX, |next| next.bar);
    run.fills.iter().filter(|f| f.bar > decided.bar && f.bar <= until).collect()
}

/// The stocks taken, then the best of those left.
fn shown(decided: &Decided) -> Vec<&Choice> {
    let (taken, left): (Vec<&Choice>, Vec<&Choice>) =
        decided.choices.iter().partition(|c| c.weight > 0.0);
    taken.into_iter().chain(left.into_iter().take(LEFT_SHOWN)).collect()
}

/// What every stock taken has at the end of its reason: a function agent's answer about the
/// whole market is said once, over the table.
fn said_of_all(decided: &Decided) -> Option<&str> {
    let mut ends = decided
        .choices
        .iter()
        .filter(|c| c.weight > 0.0)
        .map(|c| c.why.split_once(" · ").map(|(_, end)| end));
    let first = ends.next()??;
    ends.all(|end| end == Some(first)).then_some(first)
}

fn bar_time(run: &Run, bar: usize) -> Option<i64> {
    run.times.get(bar.checked_sub(run.start)?).copied()
}

/// The day of a bar, and its minute when a day has more than one.
fn date(run: &Run, bar: usize) -> String {
    let show = |t| {
        if run.days.len() == run.times.len() {
            t::date(t)
        } else {
            format!("{} {}", t::date(t), t::hm(t))
        }
    };
    bar_time(run, bar).map_or_else(|| "—".to_owned(), show)
}

/// A bar within a day is named by its start.
fn bar_word(run: &Run) -> String {
    if run.days.len() == run.times.len() {
        String::new()
    } else {
        format!(" ({} bar)", run.timeframe)
    }
}

/// The stocks `run` held after its newest decision made by `time`.
fn held(run: &Run, time: i64) -> Vec<&str> {
    let made = |d: &&Decided| bar_time(run, d.bar).is_some_and(|decided| decided <= time);
    run.decisions.iter().rev().find(made).map_or_else(Vec::new, |d| {
        d.choices.iter().filter(|c| c.weight > 0.0).map(|c| c.symbol.as_str()).collect()
    })
}

fn figures(tested: &Tested, kept: Option<&Tested>) -> gpui::Div {
    type Row = (&'static str, fn(&Metrics) -> String);
    const ROWS: [Row; 8] = [
        ("total return", |m| t::pct(m.total_return, 1)),
        ("a year", |m| t::pct(m.cagr, 1)),
        ("volatility", |m| t::pct(m.volatility, 1)),
        ("Sharpe", |m| format!("{:.2}", m.sharpe)),
        ("deepest fall", |m| t::pct(m.max_drawdown, 1)),
        ("trades won", |m| format!("{:.0}% of {}", m.win_rate * 100.0, m.trades)),
        ("in stocks", |m| format!("{:.0}%", m.exposure * 100.0)),
        ("turnover a year", |m| format!("{:.1}x", m.turnover)),
    ];
    let mut cols = vec![rest(" "), col("strategy", 78.)];
    cols.extend(kept.map(|_| col("kept", 78.)));
    cols.push(col("the group", 78.));
    let table = |rows: &[Row]| {
        let rows = rows.iter().map(|(name, show)| {
            let mut cells = vec![cell(*name, t::dim()), cell(show(&tested.run.metrics), t::text())];
            cells.extend(kept.map(|k| cell(show(&k.run.metrics), t::acc_hi())));
            cells.push(cell(show(&tested.group.metrics), t::dim()));
            row(cells)
        });
        div().flex_1().min_w(px(0.)).child(list(&cols, rows))
    };
    // With a kept run beside it the names need the whole width.
    let tables: Vec<_> = if kept.is_some() {
        vec![table(&ROWS)]
    } else {
        ROWS.chunks(ROWS.len() / 2).map(table).collect()
    };
    div()
        .flex()
        .flex_col()
        .child(div().flex().gap(px(24.)).children(tables))
        .child(div().pt(px(8.)).child(cap(
            match tested.best_beats_luck {
                Some(chance) => format!(
                    "variants tried: {} · {:.0}% that the best is not luck",
                    tested.tries,
                    chance * 100.0
                ),
                None => format!("variants tried: {}", tested.tries),
            },
            9.5,
            t::dim(),
        )))
        .child(cap("2024 and later is held out: not looked at", 9.5, t::faint()))
}

fn decision(p: &Page, run: &Run, kept: Option<&Run>, cx: &mut Context<Page>) -> AnyElement {
    let Some(last) = run.decisions.len().checked_sub(1) else {
        return norsty_ui::empty("No decisions", "the strategy never had enough history to choose")
            .into_any_element();
    };
    let at = p.picked.unwrap_or(last).min(last);
    let decided = &run.decisions[at];
    let step = |id: &'static str, label: &'static str, to: Option<usize>| {
        btn(id, label).small().active(false).on_click(cx.listener(move |p, _, _, cx| {
            if let Some(to) = to {
                p.picked = Some(to);
                cx.notify();
            }
        }))
    };
    let head = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(step("first", "⏮", Some(0)))
        .child(step("before", "◀", at.checked_sub(1)))
        .child(step("after", "▶", (at < last).then_some(at + 1)))
        .child(step("last", "⏭", Some(last)))
        .child(num(
            format!("at the close of {}{}", date(run, decided.bar), bar_word(run)),
            12.0,
            t::acc_hi(),
        ))
        .child(cap(format!("decision {} of {}", at + 1, last + 1), 9.5, t::dim()));
    let taken = decided.choices.iter().filter(|c| c.weight > 0.0).count();
    let common = kept.zip(bar_time(run, decided.bar)).map(|(kept, time)| {
        let before = held(kept, time);
        let same = held(run, time).iter().filter(|s| before.contains(s)).count();
        format!("the kept run held {} stocks then, {same} of them the same", before.len())
    });
    let of_all = said_of_all(decided);
    let choices = div()
        .child(cap(
            format!("WHY · {taken} taken of {} looked at", decided.choices.len()),
            9.5,
            t::dim(),
        ))
        .children(common.map(|text| cap(text, 9.5, t::acc_hi())))
        .children(of_all.map(|text| t::body(text.to_owned(), 12.0, t::rust())))
        .child(list(
            &[col("stock", 70.), col("score", 80.), col("share", 60.), rest("why")],
            shown(decided).into_iter().map(|c| {
                let (name, colour) = if c.weight > 0.0 {
                    (t::acc_hi(), t::text())
                } else {
                    (t::faint(), t::faint())
                };
                row([
                    cell(c.symbol.clone(), name),
                    cell(c.score.map_or_else(|| "—".to_owned(), |x| t::pct(x, 1)), colour),
                    cell(format!("{:.1}%", c.weight * 100.0), colour),
                    cell(
                        match (of_all, c.why.split_once(" · ")) {
                            (Some(all), Some((own, end))) if end == all => own.to_owned(),
                            _ => c.why.clone(),
                        },
                        colour,
                    ),
                ])
            }),
        ));
    let fills = fills_of(run, at);
    let dealt = div()
        .child(cap(format!("WHAT IT DEALT · {} fills", fills.len()), 9.5, t::dim()))
        .child(list(
            &[
                col("when", if run.days.len() == run.times.len() { 90. } else { 130. }),
                col("stock", 70.),
                col("deal", 100.),
                col("price", 80.),
                rest(" "),
            ],
            fills.into_iter().map(|f| {
                let (word, colour) =
                    if f.qty > 0.0 { ("bought", t::up_c()) } else { ("sold", t::down_c()) };
                let note = match f.cause {
                    Cause::Decision => "",
                    Cause::Gone => "stopped trading",
                };
                row([
                    cell(date(run, f.bar), t::dim()),
                    cell(f.symbol.clone(), t::text()),
                    cell(format!("{word} {}", t::qty(f.qty.abs())), colour),
                    cell(t::fmt_px(f.price), t::text()),
                    cell(note, t::dim()),
                ])
            }),
        ));
    div().flex().flex_col().gap(px(8.)).child(head).child(choices).child(dealt).into_any_element()
}

/// The test beside the code.
pub(super) fn results(p: &mut Page, open: &StrategyRow, cx: &mut Context<Page>) -> AnyElement {
    let shown = last_run(p, open, cx);
    let on_paper = super::paper::paper(p, open, cx);
    let tries = super::tries::tries(p, &open.name);
    scroll(
        "test",
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(shown)
            .child(section("On paper: expected and got"))
            .child(on_paper)
            .child(section("Its tries in the ledger"))
            .child(tries),
    )
}

/// What a strategy with function agents says when some of its questions have no answer yet.
fn to_ask(open: &StrategyRow, missing: &str, cx: &mut Context<Page>) -> AnyElement {
    let row = open.clone();
    norsty_ui::card(t::rust())
        .p(px(16.))
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon(Icon::Brain, 16.0, t::rust()))
                .child(num(format!("fn {}", open.functions.join(", fn ")), 13.0, t::rust())),
        )
        .child(t::body(
            format!("Not asked yet: {missing}."),
            12.0,
            t::text_a(0.9),
        ))
        .child(t::body(
            "Each goes to your Claude once and the answer is kept, so the same run repeats exactly and costs nothing the next time.",
            11.0,
            t::text_a(0.65),
        ))
        .child(div().flex().child(
            btn("ask-run", "Ask and run").icon(Icon::Play).call().on_click(
                cx.listener(move |p, _, _, cx| run(p, &row, Ask::Missing, cx)),
            ),
        ))
        .into_any_element()
}

fn last_run(p: &Page, open: &StrategyRow, cx: &mut Context<Page>) -> AnyElement {
    let (tested_key, kept_key) = (key("tested", &open.name), key("kept", &open.name));
    let (asked_key, kept_asked) = (key("asked", &open.name), key("kept_asked", &open.name));
    let kept = p.read::<Tested>(kept_key);
    let Some(tested) = p.read::<Tested>(tested_key) else {
        if let Some(error) = p.failed(tested_key) {
            let error = error.to_owned();
            return match error.strip_prefix(NOT_ASKED) {
                Some(missing) => to_ask(open, missing.split(';').next().unwrap_or(missing), cx),
                None => t::body(error, 12.0, t::down_c()).into_any_element(),
            };
        }
        if p.busy(tested_key) {
            let word = if open.functions.is_empty() {
                "reading the prices and running the days one by one…"
            } else {
                "running the days one by one; questions without an answer go to Claude…"
            };
            return cap(word, 11.0, t::mvp()).into_any_element();
        }
        return norsty_ui::empty(
            "Run it",
            "Every run is written to the ledger as a try, whatever it shows",
        )
        .into_any_element();
    };
    // Two curves can only be laid over each other when they run over the same days.
    let beside = kept.as_deref().filter(|k| k.run.days == tested.run.days);
    let pale = beside.map_or(&tested.group, |k| &k.run);
    let has_kept = kept.is_some();
    let keep = btn("keep", if has_kept { "Forget the kept run" } else { "Keep to compare" })
        .small()
        .active(has_kept)
        .on_click(cx.listener(move |p, _, _, cx| {
            if has_kept {
                p.forget(kept_key);
            } else {
                p.keep(tested_key, kept_key);
                let asked = p.strs.get(asked_key).cloned().unwrap_or_default();
                p.strs.insert(kept_asked, asked);
            }
            cx.notify();
        }));
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(10.))
                .child(cap(
                    format!(
                        "{} · {} · the pale line is {}",
                        p.strs.get(asked_key).map_or("", String::as_str),
                        tested.run.settings,
                        if beside.is_some() { "the kept run" } else { "the group in equal parts" }
                    ),
                    9.5,
                    t::dim(),
                ))
                .child(keep)
                .children(
                    p.strs
                        .get(kept_asked)
                        .filter(|_| has_kept)
                        .map(|asked| cap(format!("kept: {asked}"), 9.5, t::acc_hi())),
                ),
        )
        .child(div().h(px(250.)).flex().child(charts::equity(
            tested.run.equity.clone(),
            Some((if beside.is_some() { "kept" } else { "group" }, pale.equity.clone())),
        )))
        .child(figures(&tested, kept.as_deref()))
        .child(decision(p, &tested.run, kept.as_deref().map(|k| &k.run), cx))
        .into_any_element()
}
