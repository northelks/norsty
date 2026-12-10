//! Lab's Simulation tab (plan L10): one strategy's run on the open symbol, read as of a bar.
//! The slider moves the bar; the P&F and the candles show only what was known then (the
//! splits too), the fills and the strategy's decisions sit on the columns, the equity and
//! the drawdown grow to the bar, and the decision journal lists each change of position
//! with its reason (a click reads the run at its bar). Over
//! `norsty data sim SYMBOL`; no order is sent.

use std::rc::Rc;

use gpui::{AnyElement, Context, div, prelude::*, px, relative};
use nt_charts::{CandleOpts, CandleSnap, Fill, PnfOpts, PnfSnap, small};
use nt_kit::btn;
use nt_kit::theme::{self as t, big, cap, num};
use serde_json::Value;

use super::page::Page;

/// The stretches of history the P&F may be drawn from, in daily bars: the one that fills
/// the plot best wins (a quiet symbol needs years for a screen of columns, a wild one less).
const PNF_WINDOWS: [usize; 9] = [252, 378, 504, 756, 1008, 1260, 1512, 2016, 2520];
/// The plot the window is fitted to (the P&F's share of a full window, in points).
const PNF_PLOT: (f32, f32) = (1450.0, 760.0);

/// The bars to draw the P&F from: of the windows, the one whose chart covers the most of
/// the plot at the cell it would get (`max_cell` caps a short chart's cells).
fn pnf_window(bars: &[nt_data::Bar], po: &PnfOpts) -> usize {
    let quick = PnfOpts { analysis: false, ..po.clone() };
    let mut best = (bars.len().min(PNF_WINDOWS[2]), 0.0f32);
    for k in PNF_WINDOWS {
        let k = k.min(bars.len());
        let Some(built) = nt_charts::pnf::build(&bars[bars.len() - k..], &quick) else { continue };
        let cols = &built.chart.columns;
        let lo = cols.iter().map(|c| c.lo).min().unwrap_or(0);
        let hi = cols.iter().map(|c| c.hi).max().unwrap_or(0);
        let (ncol, nrow) = (cols.len() as f32, (hi - lo + 1) as f32);
        let cell = (PNF_PLOT.0 / (ncol + 2.0)).min(PNF_PLOT.1 / (nrow + 4.0)).min(po.max_cell);
        let covered = (ncol * cell / PNF_PLOT.0).min(1.0) * (nrow * cell / PNF_PLOT.1).min(1.0);
        if covered > best.1 + 0.02 {
            best = (k, covered);
        }
        if k == bars.len() {
            break;
        }
    }
    best.0
}

/// The trades of a run from its fills: a trade opens when the position leaves zero and
/// closes when it comes back; what it made is the equity's change over it.
fn trades(run: &Run, at: usize) -> Vec<small::TradeSpan> {
    let mut out = Vec::new();
    let mut held = 0.0f64;
    let mut opened: Option<usize> = None;
    let made = |a: usize, b: usize| -> f64 {
        match (run.equity.get(a), run.equity.get(b)) {
            (Some(x), Some(y)) if *x > 0.0 => y / x - 1.0,
            _ => 0.0,
        }
    };
    for &(bar, qty, _) in run.fills.iter().filter(|f| f.0 <= at) {
        let before = held;
        held += qty;
        if before.abs() < 1e-9 && held.abs() > 1e-9 {
            opened = Some(bar);
        } else if before.abs() > 1e-9 && held.abs() < 1e-9 {
            if let Some(from) = opened.take() {
                out.push(small::TradeSpan { from, to: bar, ret: made(from, bar), open: false });
            }
        }
    }
    if let Some(from) = opened {
        out.push(small::TradeSpan { from, to: at, ret: made(from, at), open: true });
    }
    out
}

/// The run as the tab reads it.
struct Run {
    bars: Vec<nt_data::Bar>,
    /// `(first bar of the new shares, ratio)`.
    splits: Vec<(usize, f64)>,
    equity: Vec<f64>,
    bench: Vec<f64>,
    drawdown: Vec<f64>,
    /// `(bar, quantity, price)`.
    fills: Vec<(usize, f64, f64)>,
    steps: Vec<Value>,
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().into_iter().flatten().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

fn run_of(v: &Value) -> Run {
    let t: Vec<i64> = v["t"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
    let (o, h, l, c) = (floats(&v["o"]), floats(&v["h"]), floats(&v["l"]), floats(&v["c"]));
    let bars = (0..t.len().min(c.len()))
        .map(|i| nt_data::Bar {
            t: t[i],
            o: o.get(i).copied().unwrap_or(c[i]),
            h: h.get(i).copied().unwrap_or(c[i]),
            l: l.get(i).copied().unwrap_or(c[i]),
            c: c[i],
            v: 0.0,
        })
        .collect();
    let splits = v["splits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((usize::try_from(s.get(0)?.as_u64()?).ok()?, s.get(1)?.as_f64()?)))
        .collect();
    let fills = v["fills"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some((
                usize::try_from(f["bar"].as_u64()?).ok()?,
                f["qty"].as_f64()?,
                f["price"].as_f64()?,
            ))
        })
        .collect();
    Run {
        bars,
        splits,
        equity: floats(&v["equity"]),
        bench: floats(&v["bench"]),
        drawdown: floats(&v["drawdown"]),
        fills,
        steps: v["steps"].as_array().cloned().unwrap_or_default(),
    }
}

/// The bars `0..=at` adjusted for the splits that took effect by `at`, as a reader then
/// saw them; a fill's price is in the money of its own bar and is adjusted the same way.
fn as_of(run: &Run, at: usize) -> (Vec<nt_data::Bar>, impl Fn(usize) -> f64 + '_) {
    let known: Vec<(usize, f64)> =
        run.splits.iter().copied().filter(|(bar, ratio)| *bar <= at && *ratio > 0.0).collect();
    let factor = move |i: usize| -> f64 {
        known.iter().filter(|(bar, _)| *bar > i).map(|(_, ratio)| ratio).product()
    };
    let bars = run.bars[..=at.min(run.bars.len() - 1)]
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let f = factor(i);
            nt_data::Bar { t: b.t, o: b.o / f, h: b.h / f, l: b.l / f, c: b.c / f, v: b.v }
        })
        .collect();
    (bars, factor)
}

fn date(ts: i64) -> String {
    let (y, m, d) = nt_data::cal::civil(nt_data::cal::ny_day(ts));
    format!("{y}-{m:02}-{d:02}")
}

fn set_at(p: &mut Page, at: usize, cx: &mut Context<Page>) {
    p.nums.insert("sim_at", at as f64);
    cx.notify();
}

pub fn simulation(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let sym = p.h(cx).symbol.clone();
    if p.strs.get("sim_for") != Some(&sym) && !p.busy("sim") {
        p.strs.insert("sim_for", sym.clone());
        p.data.remove("sim");
        p.nums.remove("sim_at");
        p.fetch("sim", vec!["sim".into(), sym.clone()], cx);
    }
    if let Some(e) = p.failed("sim") {
        return cap(e.to_string(), 11.0, t::down_c()).into_any_element();
    }
    let Some(v) = p.got("sim") else {
        return cap(format!("running pnf_trend on {sym}…"), 11.0, t::dim()).into_any_element();
    };
    let run = run_of(v);
    if run.bars.is_empty() {
        return cap(format!("no daily bars of {sym}"), 11.0, t::dim()).into_any_element();
    }
    let chart = v["chart"].clone();
    let metrics = v["metrics"].clone();
    let last = run.bars.len() - 1;
    let at = (p.num("sim_at", last as f64) as usize).min(last);
    let (bars, factor) = as_of(&run, at);
    let fills: Vec<Fill> = run
        .fills
        .iter()
        .filter(|(bar, _, _)| *bar <= at)
        .filter_map(|(bar, qty, price)| {
            Some(Fill {
                t: run.bars.get(*bar)?.t,
                price: price / factor(*bar),
                buy: *qty > 0.0,
                label: format!("{qty:+.0}"),
            })
        })
        .collect();
    let bars = Rc::new(bars);
    let px_now = bars.last().map_or(0.0, |b| b.c);
    let po = PnfOpts {
        box_size: chart["box"].as_f64().unwrap_or(1.0),
        reversal: chart["reversal"].as_i64().unwrap_or(3),
        method: if chart["method"] == "Close" {
            norsty_pnf::Method::Close
        } else {
            norsty_pnf::Method::HighLow
        },
        scale: norsty_pnf::ScaleKind::Pct,
        analysis: true,
        max_cell: 18.0,
        ..Default::default()
    };
    // Ten years at a 1% box are some 300 rows, more than the plot holds: the P&F is drawn
    // from the stretch before the bar that fills the plot best.
    let window = pnf_window(&bars, &po);
    let recent = Rc::new(bars[bars.len().saturating_sub(window)..].to_vec());
    let built = Rc::new(std::cell::RefCell::new(nt_charts::pnf::build(&recent, &po)));
    let psnap =
        Rc::new(PnfSnap { bars: recent, px: px_now, fills: fills.clone(), ..Default::default() });
    let csnap = Rc::new(CandleSnap {
        bars: bars.clone(),
        tf: Some(nt_data::Tf::D1),
        px: px_now,
        fills,
        ..Default::default()
    });
    let copts = Rc::new(CandleOpts { span: 160.min(bars.len()), ..Default::default() });

    // The decision journal: the bars where the strategy changed its target.
    let decisions: Vec<(usize, String)> = run
        .steps
        .iter()
        .filter(|s| !s["target"].is_null())
        .filter_map(|s| {
            let bar = s["bar"].as_u64()? as usize;
            let note = s["notes"][0].as_str().unwrap_or("").to_owned();
            Some((
                bar,
                format!(
                    "{} → {:.0}% · {note}",
                    date(run.bars.get(bar)?.t),
                    s["target"].as_f64()? * 100.0
                ),
            ))
        })
        .collect();

    let upto = |xs: &[f64]| xs[..=at.min(xs.len().saturating_sub(1))].to_vec();
    let (equity, bench, drawdown) = (upto(&run.equity), upto(&run.bench), upto(&run.drawdown));
    let eq_now = equity.last().copied().unwrap_or(0.0);
    let dd_now = drawdown.last().copied().unwrap_or(0.0);

    let head = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(big(date(run.bars[at].t), 15.0, t::acc_hi()))
        .child(cap(
            format!(
                "pnf_trend · {} × {} {} · bar {at} of {last} · P&F of the {:.1} years to the bar",
                po.box_size,
                po.reversal,
                chart["method"].as_str().unwrap_or(""),
                window as f64 / 252.0
            ),
            9.5,
            t::dim(),
        ))
        .child(div().flex_1())
        .child(btn("sim-end", "end").small().on_click(cx.listener(move |p, _, _, cx| {
            set_at(p, last, cx);
        })));
    let slider = nt_kit::slider(
        "sim-at",
        at as f64,
        0.0,
        last as f64,
        1.0,
        cx.listener(|p, v: &f64, _, cx| set_at(p, v.max(0.0) as usize, cx)),
    );
    let figures = cap(
        format!(
            "AS OF THE BAR · EQUITY {eq_now:.0} · DRAWDOWN {:.1}% · WHOLE RUN: {} TRADES · RETURN {:+.1}% · SHARPE {:.2} · MAX DRAWDOWN {:.1}%",
            dd_now * 100.0,
            metrics["trades"],
            metrics["total_return"].as_f64().unwrap_or(0.0) * 100.0,
            metrics["sharpe"].as_f64().unwrap_or(0.0),
            metrics["max_drawdown"].as_f64().unwrap_or(0.0) * 100.0,
        ),
        9.5,
        t::dim(),
    );
    let spans = trades(&run, at);
    let (won, lost) = spans
        .iter()
        .filter(|tr| !tr.open)
        .fold((0, 0), |a, tr| if tr.ret >= 0.0 { (a.0 + 1, a.1) } else { (a.0, a.1 + 1) });
    let pnf_panel = div().flex_1().min_h(px(260.)).flex().child(nt_charts::pnf(
        psnap,
        built,
        Rc::new(po),
        Rc::default(),
    ));
    let profit_panel = div()
        .h(px(300.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .gap(px(14.))
                .child(cap("PROFIT · EACH BAND A TRADE, GREEN MADE, RED LOST", 9.0, t::faint()))
                .child(div().flex_1())
                .child(num(format!("{won} won"), 10.5, t::up_c()))
                .child(num(format!("{lost} lost"), 10.5, t::down_c()))
                .child(num("— buy and hold, own scale".to_owned(), 10.5, t::c(0.5))),
        )
        .child(div().flex_1().min_h(px(0.)).child(small::profit(
            equity,
            bench,
            drawdown,
            spans,
            run.equity.len().max(run.bars.len()),
        )));
    let list = div()
        .id("sim-decisions")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.))
        .children(decisions.into_iter().enumerate().map(|(k, (bar, text))| {
            let here = bar == at;
            div()
                .id(("sim-decision", k))
                .cursor_pointer()
                .px(px(4.))
                .py(px(1.))
                .when(here, |d| d.bg(t::c(0.08)))
                .hover(|d| d.bg(t::c(0.05)))
                .on_click(cx.listener(move |p, _, _, cx| set_at(p, bar, cx)))
                .child(num(text, 10.5, if here { t::acc_hi() } else { t::text() }))
        }));
    let side = div()
        .w(relative(0.36))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().h(relative(0.42)).flex_shrink_0().flex().child(nt_charts::candles(
            csnap,
            copts,
            Rc::default(),
        )))
        .child(cap("DECISIONS · CLICK ONE TO READ THE RUN AT ITS BAR", 9.0, t::faint()))
        .child(list);
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(head)
        .child(slider)
        .child(figures)
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(pnf_panel)
                        .child(profit_panel),
                )
                .child(side),
        )
        .into_any_element()
}
