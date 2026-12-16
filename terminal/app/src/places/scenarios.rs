//! Lab's Scenarios tab (plan L10): the strategy's synthetic P&F cases as a test runner, a
//! green or red line each (`norsty data scenarios`); the picked case shows its chart with
//! the strategy's decisions on the columns and what the trace says at each of them.

use std::rc::Rc;

use gpui::{AnyElement, Context, div, prelude::*, px};
use nt_charts::{Fill, PnfOpts, PnfSnap};
use nt_data::proto::gates::{Case, Scenarios};
use nt_kit::theme::{self as t, cap, num};

use super::page::Page;

/// A made-up first day for the cases' bars (2001-01-02, a day a bar).
const FIRST_DAY: i64 = 978_393_600;

fn case_view(case: &Case) -> gpui::Div {
    let closes: Vec<f64> = case.close.clone().unwrap_or_default();
    let bars: Vec<nt_data::Bar> = closes
        .iter()
        .enumerate()
        .map(|(i, c)| nt_data::Bar {
            t: FIRST_DAY + i as i64 * 86_400,
            o: *c,
            h: *c,
            l: *c,
            c: *c,
            v: 0.0,
        })
        .collect();
    let decisions = case.decisions.clone().unwrap_or_default();
    let fills: Vec<Fill> = decisions
        .iter()
        .filter_map(|d| {
            let bar = usize::try_from(d.bar).ok()?;
            let target = d.target;
            Some(Fill {
                t: bars.get(bar)?.t,
                price: *closes.get(bar)?,
                buy: target > 0.0,
                label: format!("{:.0}%", target * 100.0),
            })
        })
        .collect();
    let bars = Rc::new(bars);
    let po = PnfOpts {
        box_size: 1.0,
        reversal: 3,
        method: norsty_pnf::Method::Close,
        scale: norsty_pnf::ScaleKind::Pct,
        analysis: true,
        max_cell: 36.0,
        ..Default::default()
    };
    let built = Rc::new(std::cell::RefCell::new(nt_charts::pnf::build(&bars, &po)));
    let snap = Rc::new(PnfSnap {
        bars,
        px: closes.last().copied().unwrap_or(0.0),
        fills,
        ..Default::default()
    });
    // What the trace said at each decision.
    let steps = case.steps.clone().unwrap_or_default();
    let said: Vec<String> = decisions
        .iter()
        .filter_map(|d| {
            let step = steps.iter().find(|s| s.bar == d.bar)?;
            Some(format!(
                "bar {} · column {} ({}) → {:.0}% · {}",
                d.bar,
                step.columns,
                step.last_column,
                d.target * 100.0,
                step.notes.join("; ")
            ))
        })
        .collect();
    let chart = div()
        .w(px(620.))
        .flex_shrink_0()
        .h_full()
        .p(px(8.))
        .bg(t::c(0.02))
        .flex()
        .child(nt_charts::pnf(snap, built, Rc::new(po), Rc::default()));
    let notes = div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(cap("THE CASE", 9.0, t::faint()))
        .child(num(format!("{} · {} arrival", case.tokens, case.arrival), 13.0, t::text()))
        .child(div().pt(px(12.)).child(cap(
            "WHAT THE TRACE SAID AT EACH DECISION",
            9.0,
            t::faint(),
        )))
        .children(case.error.as_ref().map(|e| num(e.clone(), 11.0, t::down_c())))
        .children(said.into_iter().map(|s| {
            div()
                .p(px(8.))
                .border_l_2()
                .border_color(t::alpha(t::up_c(), 0.6))
                .bg(t::c(0.03))
                .child(div().text_size(px(11.5)).text_color(t::text()).child(s))
        }))
        .when(decisions.is_empty(), |d| d.child(num("no decision".to_owned(), 11.0, t::dim())));
    div().size_full().flex().gap(px(20.)).child(chart).child(notes)
}

pub fn scenarios(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    if !p.strs.contains_key("scenarios_for") && !p.busy("scenarios") {
        p.strs.insert("scenarios_for", "pnf_trend".into());
        p.fetch("scenarios", vec!["scenarios".into()], cx);
    }
    let answer = p.read::<Scenarios>("scenarios");
    if let Some(e) = p.failed("scenarios") {
        return cap(e.to_string(), 11.0, t::down_c()).into_any_element();
    }
    let Some(v) = answer else {
        return cap("running the cases…", 11.0, t::dim()).into_any_element();
    };
    let cases = &v.cases;
    let picked = p.picked.unwrap_or(0).min(cases.len().saturating_sub(1));
    let all_ok = v.passed == cases.len() as u64;
    let list = div()
        .w(px(480.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(cap(
            format!("{} · {} OF {} PASS", v.strategy.to_uppercase(), v.passed, cases.len()),
            10.0,
            if all_ok { t::up_c() } else { t::down_c() },
        ))
        .child(div().pb(px(6.)).child(cap(
            "a case is a token string built into bars that make exactly that chart",
            9.0,
            t::faint(),
        )))
        .children(cases.iter().enumerate().map(|(i, c)| {
            let ok = c.ok;
            let colour = if ok { t::up_c() } else { t::down_c() };
            div()
                .id(("scenario", i))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(6.))
                .py(px(4.))
                .cursor_pointer()
                .when(i == picked, |d| d.bg(t::c(0.08)))
                .hover(|d| d.bg(t::c(0.05)))
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.picked = Some(i);
                    cx.notify();
                }))
                .child(div().w(px(8.)).h(px(8.)).bg(colour))
                .child(num(if ok { "PASS" } else { "FAIL" }.to_owned(), 10.0, colour))
                .child(num(c.name.clone(), 11.0, t::text()))
        }));
    div()
        .size_full()
        .flex()
        .gap(px(24.))
        .child(list)
        .children(cases.get(picked).map(|c| div().flex_1().min_w(px(0.)).child(case_view(c))))
        .into_any_element()
}
