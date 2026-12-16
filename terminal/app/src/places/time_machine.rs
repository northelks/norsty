//! The time machine (plan V2, Agents → Studies): the open symbol's P&F built bar by bar
//! under a slider. The chart holds only the bars up to the one picked, and beside it the
//! fact log (C8) lists what was known by then: a fact appears at the bar it became known
//! (`known_at`), which can be later than the column it is about. The time rule made visible.

use std::rc::Rc;

use gpui::{AnyElement, Context, div, prelude::*, px};
use norsty_pnf::facts::{Fact, FactLog, Known};
use norsty_pnf::patterns::{Rules, Side};
use norsty_pnf::{Method, ScaleKind, Series};
use nt_charts::{PnfOpts, PnfSnap};
use nt_kit::btn;
use nt_kit::theme::{self as t, big, cap, num};

use super::page::Page;

/// The chart the machine draws: a 1% box, 3-box reversal, highs and lows.
const BOX_PCT: f64 = 1.0;
const REVERSAL: i64 = 3;

fn side(side: Side) -> &'static str {
    match side {
        Side::Buy => "buy",
        Side::Sell => "sell",
    }
}

/// A fact in words, its prices in the chart's money.
fn words(fact: &Fact, price: impl Fn(i64) -> f64) -> String {
    match fact {
        Fact::Box { column, kind, level } => {
            format!("box {kind:?} at {:.2} in column {column}", price(*level))
        }
        Fact::Event(e) => format!(
            "{:?} {} at {:.2}, column {}",
            e.pattern,
            side(e.side),
            price(e.level),
            e.column
        ),
        Fact::LineDrawn(l) => format!("{:?} 45° line from column {}", l.trend, l.column),
        Fact::LineBroken { line, column, .. } => {
            format!("{:?} line of column {} broken in column {column}", line.trend, line.column)
        }
        Fact::CountEstablished(c) => format!("count {} to {:.2}", side(c.side), price(c.target)),
        Fact::CountActivated(c) => {
            format!("count {} to {:.2} active", side(c.side), price(c.target))
        }
        Fact::CountAchieved(c) => format!("count {} to {:.2} met", side(c.side), price(c.target)),
        Fact::CountNegated(c) => {
            format!("count {} to {:.2} negated", side(c.side), price(c.target))
        }
    }
}

fn set_at(p: &mut Page, at: usize, cx: &mut Context<Page>) {
    p.nums.insert("tm_at", at as f64);
    cx.notify();
}

pub fn time_machine(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    let symbol = h.symbol.clone();
    let bars: Vec<nt_data::Bar> = h.world.daily(&symbol).to_vec();
    if bars.len() < 2 {
        return cap(format!("no daily bars of {symbol} yet"), 11.0, t::dim()).into_any_element();
    }
    let (close, high, low): (Vec<f64>, Vec<f64>, Vec<f64>) = (
        bars.iter().map(|b| b.c).collect(),
        bars.iter().map(|b| b.h).collect(),
        bars.iter().map(|b| b.l).collect(),
    );
    let series = Series { close: &close, high: Some(&high), low: Some(&low), open: None };
    let Ok(chart) = norsty_pnf::build(series, BOX_PCT, REVERSAL, Method::HighLow, ScaleKind::Pct)
    else {
        return cap(format!("no chart of {symbol}"), 11.0, t::down_c()).into_any_element();
    };
    // The log of the whole chart; its prefix by a bar is what a chart of the bars up to it
    // says (C8's property, tested in norsty_pnf).
    let log = FactLog::of_chart(&chart, &Rules::default());
    let last = bars.len() - 1;
    if p.strs.get("tm_for") != Some(&symbol) {
        p.strs.insert("tm_for", symbol.clone());
        p.nums.insert("tm_at", last as f64);
    }
    let at = (p.num("tm_at", last as f64) as usize).min(last);
    let price = |level: i64| chart.scale.price(level);
    let known: Vec<&Known> =
        log.as_of(at).iter().filter(|k| !matches!(k.fact, Fact::Box { .. })).collect();
    let date = |bar: usize| bars.get(bar).map_or_else(String::new, |b| t::date(b.t));
    let rows = known.iter().rev().take(40).enumerate().map(|(i, k)| {
        let new = k.bar == at;
        div()
            .id(("tm-fact", i))
            .flex()
            .gap(px(10.))
            .py(px(2.))
            .when(new, |d| d.bg(t::alpha(t::acc_hi(), 0.12)))
            .child(div().w(px(84.)).flex_shrink_0().child(num(
                date(k.bar),
                10.0,
                if new { t::acc_hi() } else { t::faint() },
            )))
            .child(num(words(&k.fact, price), 10.5, if new { t::text() } else { t::text_a(0.75) }))
    });
    let po = PnfOpts {
        box_size: BOX_PCT,
        reversal: REVERSAL,
        method: Method::HighLow,
        scale: ScaleKind::Pct,
        analysis: true,
        max_cell: 16.0,
        ..Default::default()
    };
    let known_bars = Rc::new(bars[..=at].to_vec());
    let built = Rc::new(std::cell::RefCell::new(nt_charts::pnf::build(&known_bars, &po)));
    let snap = Rc::new(PnfSnap {
        px: known_bars.last().map_or(0.0, |b| b.c),
        bars: known_bars,
        ..Default::default()
    });
    let new_here = log.at(at).iter().filter(|k| !matches!(k.fact, Fact::Box { .. })).count();
    let head = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(big(date(at), 15.0, t::acc_hi()))
        .child(cap(
            format!(
                "{symbol} · {BOX_PCT}% × {REVERSAL} HL · bar {at} of {last} · {} facts known · {new_here} new at this bar",
                known.len()
            ),
            9.5,
            t::dim(),
        ))
        .child(div().flex_1())
        .child(btn("tm-back", "◀ bar").small().on_click(cx.listener(move |p, _, _, cx| set_at(p, at.saturating_sub(1), cx))))
        .child(btn("tm-next", "bar ▶").small().on_click(cx.listener(move |p, _, _, cx| set_at(p, (at + 1).min(last), cx))))
        .child(btn("tm-end", "now").small().on_click(cx.listener(move |p, _, _, cx| set_at(p, last, cx))));
    let slider = nt_kit::slider(
        "tm-at",
        at as f64,
        0.0,
        last as f64,
        1.0,
        cx.listener(|p, v: &f64, _, cx| set_at(p, v.max(0.0) as usize, cx)),
    );
    div()
        .size_full()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(head)
        .child(slider)
        .child(cap(
            "the chart holds only the bars up to the one picked; a fact shows from the bar it became known, lit on that bar",
            9.0,
            t::faint(),
        ))
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .gap(px(16.))
                .child(div().flex_1().min_w(px(0.)).flex().child(nt_charts::pnf(snap, built, Rc::new(po), Rc::default())))
                .child(
                    div()
                        .w(px(520.))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .child(cap("KNOWN BY THIS BAR, NEWEST FIRST", 9.0, t::dim()))
                        .children(rows),
                ),
        )
        .into_any_element()
}
