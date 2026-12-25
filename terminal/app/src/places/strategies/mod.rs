//! The Strategies section: every strategy on the left; in the middle the Rust of the one
//! picked, in steps with its numbers to turn, over a talk with Claude; on the right its test:
//! what a run on history showed, what paper trading made of it and what all its tries are
//! worth.

mod numbers;
mod paper;
mod reading;
mod talk;
mod test;
mod tries;

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use gpui::{AnyElement, Context, ScrollHandle, div, prelude::*, px, relative};
use norsty_proto::methods::{ResearchLedger, StrategiesList, StrategiesNew, StrategiesTest};
use norsty_proto::params::Nothing;
use norsty_proto::research::Ledger;
use norsty_proto::strategies::{Made, NewArgs, Origin, StrategyRow, TestArgs};
use norsty_ui::overlay::ToastKind;
use norsty_ui::theme::{self as t, big, cap};
use norsty_ui::{Icon, btn, entry, segmented};

use super::page::Page;
use crate::claude::Talk;

const GROUPS: [usize; 4] = [20, 50, 100, 200];
/// Every strategy's bars in one order, whichever of them is its usual one.
const BARS: [&str; 5] = ["5m", "15m", "30m", "1h", "1d"];
const YEARS: [&str; 3] = ["2018", "2020", "2022"];

/// The lines of each piece of each step of a file, with their colours.
type Painted = Rc<reading::Shown>;

/// What the section keeps between frames.
#[derive(Default)]
pub struct Lab {
    /// The strategy whose code is open: another one starts from its first line.
    reads: String,
    /// The runs that are not over: each adds a try when it is.
    running: Vec<&'static str>,
    /// The open file of the picked strategy, and whether its folded lines are shown.
    file: usize,
    whole: bool,
    numbers: numbers::Numbers,
    scroll: ScrollHandle,
    /// The open file with its colours.
    painted: Option<(String, Painted)>,
    /// The settings turned away from the usual ones, by strategy.
    settings: HashMap<String, BTreeMap<String, usize>>,
    talks: HashMap<String, Talk>,
    talk_scroll: ScrollHandle,
    /// The lines of the talk at the last frame: more of them scroll it to the end.
    heard: usize,
}

/// The page keeps an answer a strategy: `what:strategy`.
fn key(what: &str, strategy: &str) -> &'static str {
    norsty_ui::intern(&format!("{what}:{strategy}"))
}

/// Makes a strategy of the user's own, a copy of `from` or a pattern to fill, and opens it.
fn make(p: &mut Page, from: Option<&str>, cx: &mut Context<Page>) {
    let rows = p.read::<Vec<StrategyRow>>("strategies");
    let taken = |name: &str| rows.iter().flat_map(|rows| rows.iter()).any(|r| r.name == name);
    let first = format!("my_{}", from.unwrap_or("strategy"));
    let name = std::iter::once(first.clone())
        .chain((2..).map(|n| format!("{first}_{n}")))
        .find(|name| !taken(name))
        .unwrap_or(first);
    p.forget("made");
    p.fetch::<StrategiesNew>("made", &NewArgs { name, from: from.map(str::to_owned) }, cx);
}

/// Opens the strategy that was made, or says why it was not.
fn made(p: &mut Page, cx: &mut Context<Page>) {
    match p.take::<Made>("made") {
        Some(Ok(made)) => {
            p.hub.update(cx, |h, _| h.strategy.clone_from(&made.name));
            p.fetch::<StrategiesList>("strategies", &Nothing {}, cx);
            crate::shell::toast(cx, "Yours to change", &made.path, ToastKind::Ok);
        }
        Some(Err(why)) => crate::shell::toast(cx, "Not made", &why, ToastKind::Warn),
        None => {}
    }
}

/// The Strategies section.
pub fn section(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    p.fetch_once::<StrategiesList>("strategies", &Nothing {}, cx);
    made(p, cx);
    let before = p.lab.running.len();
    let running = std::mem::take(&mut p.lab.running);
    p.lab.running = running.into_iter().filter(|tested| p.busy(tested)).collect();
    if p.lab.running.len() < before {
        p.forget("ledger");
    }
    p.fetch_once::<ResearchLedger>("ledger", &Nothing {}, cx);
    let Some(rows) = p.read::<Vec<StrategyRow>>("strategies") else {
        let word = p.failed("strategies").unwrap_or("reading…").to_owned();
        return norsty_ui::waiting(word).into_any_element();
    };
    let picked = p.h(cx).strategy.clone();
    let Some(open) = rows.iter().find(|r| r.name == picked).or_else(|| rows.first()) else {
        return norsty_ui::waiting("no strategies").into_any_element();
    };
    talk::look(p, &open.name, cx);
    let code = reading::reading(p, open, cx);
    let test = test::results(p, open, cx);
    div()
        .size_full()
        .flex()
        .child(names(p, &rows, &open.name, cx))
        .child(
            div().flex_1().min_w(px(0.)).flex().flex_col().child(head(p, open, cx)).child(
                div().flex_1().min_h(px(0.)).flex().child(code).child(
                    div()
                        .w(relative(0.46))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .border_l_1()
                        .border_color(t::c(0.16))
                        .child(test),
                ),
            ),
        )
        .into_any_element()
}

/// The strategies on the left.
fn names(p: &Page, rows: &[StrategyRow], open: &str, cx: &mut Context<Page>) -> AnyElement {
    let ledger = p.read::<Ledger>("ledger");
    let on_paper = p
        .h(cx)
        .views
        .paper
        .as_ref()
        .and_then(|paper| paper.plan.as_ref())
        .map(|plan| plan.strategy.clone());
    let tries = |name: &str| {
        let family = tries::family(ledger.as_deref()?, name)?;
        Some(format!("{} {}", family.trials, if family.trials == 1 { "try" } else { "tries" }))
    };
    div()
        .id("strategy-names")
        .w(px(270.))
        .flex_shrink_0()
        .h_full()
        .overflow_y_scroll()
        .border_r_1()
        .border_color(t::c(0.1))
        .child(div().px(px(12.)).pt(px(12.)).pb(px(8.)).child(cap(
            format!("STRATEGIES · {}", rows.len()),
            10.0,
            t::dim(),
        )))
        .children(rows.iter().enumerate().map(|(i, r)| {
            let state = if on_paper.as_ref() == Some(&r.name) {
                Some(("on paper".into(), t::paper()))
            } else if p.busy(key("tested", &r.name)) {
                Some(("running".into(), t::mvp()))
            } else if r.origin == Origin::NotBuilt {
                Some(("not built".into(), t::mvp()))
            } else {
                tries(&r.name).map(|word| (word.into(), t::faint()))
            };
            let name = r.name.clone();
            entry(("strategy", i), &r.name, &r.what, state, t::mvp(), r.name == open)
                .when(!r.functions.is_empty(), |d| {
                    d.child(div().flex().gap(px(6.)).children(
                        r.functions.iter().map(|f| t::num(format!("fn {f}"), 9.0, t::rust())),
                    ))
                })
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.hub.update(cx, |h, _| h.strategy.clone_from(&name));
                    p.picked = None;
                    cx.notify();
                }))
        }))
        .child(
            div()
                .p(px(12.))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(8.))
                .child(
                    btn("new-strategy", "New strategy")
                        .small()
                        .tip("A file of your own with a small strategy to start from")
                        .on_click(cx.listener(|p, _, _, cx| make(p, None, cx))),
                )
                .child(t::body(
                    "Yours live in ~/.norsty/strategies. With a name of your choice: \
norsty strategy new NAME",
                    9.5,
                    t::faint(),
                )),
        )
        .into_any_element()
}

fn pick(p: &Page, name: &str, first: usize, count: usize) -> usize {
    (p.num(name, first as f64) as usize).min(count.saturating_sub(1))
}

/// Whether the model may be asked what function agents have not answered yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    KeptOnly,
    Missing,
}

/// The bars `strategy` runs on, the finest first.
fn bars_of(strategy: &StrategyRow) -> Vec<&'static str> {
    BARS.into_iter().filter(|name| strategy.timeframes.iter().any(|t| t == name)).collect()
}

/// Where its usual bars are among `bars`.
fn usual_bars(strategy: &StrategyRow, bars: &[&str]) -> usize {
    bars.iter().position(|name| strategy.timeframes.first().is_some_and(|t| t == name)).unwrap_or(0)
}

/// Runs `strategy` as the bar over it says, with the settings turned.
fn run(p: &mut Page, strategy: &StrategyRow, ask: Ask, cx: &mut Context<Page>) {
    let tested = key("tested", &strategy.name);
    if p.busy(tested) {
        return;
    }
    let (group, year) = (pick(p, "group", 2, GROUPS.len()), pick(p, "year", 0, YEARS.len()));
    let bars = bars_of(strategy);
    let usual = usual_bars(strategy, &bars);
    let chosen = pick(p, key("bars", &strategy.name), usual, bars.len());
    let question = TestArgs {
        name: strategy.name.clone(),
        group: Some(GROUPS[group]),
        timeframe: bars.get(chosen).map(|&name| name.to_owned()),
        from: Some(format!("{}-01-01", YEARS[year])),
        settings: p.lab.settings.get(&strategy.name).cloned().unwrap_or_default(),
        ask: ask == Ask::Missing,
    };
    let asked = format!(
        "{} bars, {} stocks from {}",
        question.timeframe.as_deref().unwrap_or("1d"),
        GROUPS[group],
        YEARS[year]
    );
    p.strs.insert(key("asked", &strategy.name), asked);
    p.picked = None;
    p.forget(tested);
    p.fetch::<StrategiesTest>(tested, &question, cx);
    p.lab.running.push(tested);
}

/// The name and the run.
fn head(p: &Page, open: &StrategyRow, cx: &mut Context<Page>) -> AnyElement {
    let choice = |id: &'static str, items: &[&str], first: usize, cx: &mut Context<Page>| {
        segmented(
            id,
            items,
            pick(p, id, first, items.len()),
            cx.listener(move |p, i: &usize, _, cx| {
                p.nums.insert(id, *i as f64);
                cx.notify();
            }),
        )
    };
    let bars = bars_of(open);
    let usual = usual_bars(open, &bars);
    let groups = GROUPS.map(|g| g.to_string());
    let running = p.busy(key("tested", &open.name));
    let row = open.clone();
    div()
        .px(px(14.))
        .py(px(8.))
        .border_b_1()
        .border_color(t::c(0.1))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(big(open.name.clone(), 18.0, t::text()))
        .child(cap("BARS", 9.0, t::dim()))
        .child(choice(key("bars", &open.name), &bars, usual, cx))
        .child(cap("STOCKS", 9.0, t::dim()))
        .child(choice("group", &groups.each_ref().map(String::as_str), 2, cx))
        .child(cap("FROM", 9.0, t::dim()))
        .child(choice("year", &YEARS, 0, cx))
        .child(
            btn("run", if running { "Running…" } else { "Run" })
                .icon(Icon::Play)
                .call()
                .disabled(running || open.origin == Origin::NotBuilt)
                .tip("Test it on history; every run is a try in the ledger")
                .on_click(cx.listener(move |p, _, _, cx| run(p, &row, Ask::KeptOnly, cx))),
        )
        .into_any_element()
}
