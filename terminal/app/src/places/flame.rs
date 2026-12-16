//! The agents' flame graph (plan V4, Agents → Runtime): one run of the journal, a row per
//! agent and its model calls laid end to end, each as wide as the time it took, coloured
//! by its LLM function; under it the totals per function (calls, seconds, tokens, money).
//! A run's clock can be virtual (a replay over months), so the calls are stacked by the
//! time they took, not placed on the run's clock.

use std::collections::BTreeMap;

use gpui::{AnyElement, Context, Hsla, div, prelude::*, px, relative};
use nt_data::proto::agents::{Log, LogRow};
use nt_kit::chip;
use nt_kit::theme::{self as t, cap, num};

use super::page::Page;

/// A function's colour, the same each time it shows.
fn colour(function: &str) -> Hsla {
    // Green and red say a gain and a loss elsewhere: not used here.
    let palette = [t::info(), t::agent(), t::acc_hi(), t::alert(), t::mvp()];
    let hash =
        function.bytes().fold(0usize, |h, b| h.wrapping_mul(31).wrapping_add(usize::from(b)));
    palette[hash % palette.len()]
}

/// A function's name without its version (`read_chart@1` → `read_chart`).
fn function_of(row: &LogRow) -> String {
    row.function.as_deref().unwrap_or("?").split('@').next().unwrap_or("?").to_owned()
}

pub fn flame(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    if p.got("flame_log").is_none() && !p.busy("flame_log") && p.failed("flame_log").is_none() {
        p.fetch("flame_log", vec!["log".into(), "--limit".into(), "5000".into()], cx);
    }
    let answer = p.read::<Log>("flame_log");
    if let Some(e) = p.failed("flame_log") {
        return cap(e.to_owned(), 11.0, t::down_c()).into_any_element();
    }
    let Some(log) = answer else {
        return cap("reading the journal…", 11.0, t::dim()).into_any_element();
    };
    // The runs that made model calls, newest first (the log comes newest first).
    let mut runs: Vec<String> = Vec::new();
    for row in log.rows.iter().filter(|r| r.kind == "call") {
        if !runs.contains(&row.run) {
            runs.push(row.run.clone());
        }
    }
    if runs.is_empty() {
        return nt_kit::empty(
            "No model calls yet",
            "norsty run think SYMBOL: a researcher, critic and auditor cycle",
        )
        .into_any_element();
    }
    let picked = p
        .strs
        .get("flame_run")
        .filter(|r| runs.contains(r))
        .cloned()
        .unwrap_or_else(|| runs[0].clone());
    // Oldest first inside the run: the order the calls came in.
    let calls: Vec<&LogRow> =
        log.rows.iter().rev().filter(|r| r.kind == "call" && r.run == picked).collect();
    let mut agents: Vec<String> = Vec::new();
    for call in &calls {
        if !agents.contains(&call.agent) {
            agents.push(call.agent.clone());
        }
    }
    let ms = |r: &LogRow| r.ms.unwrap_or(0) as f64;
    let longest = agents
        .iter()
        .map(|a| calls.iter().filter(|c| c.agent == *a).map(|c| ms(c)).sum::<f64>())
        .fold(1.0, f64::max);
    let rows = agents.iter().map(|agent| {
        let mine: Vec<&&LogRow> = calls.iter().filter(|c| c.agent == *agent).collect();
        let total: f64 = mine.iter().map(|c| ms(c)).sum();
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(div().w(px(110.)).flex_shrink_0().child(num(agent.clone(), 10.5, t::agent())))
            .child(div().flex_1().h(px(22.)).flex().child(
                div().w(relative((total / longest) as f32)).h_full().flex().children(
                    mine.iter().map(|c| {
                        let f = function_of(c);
                        let share = if total > 0.0 { ms(c) / total } else { 0.0 };
                        div()
                            .w(relative(share as f32))
                            .h_full()
                            .border_r_1()
                            .border_color(t::bg0())
                            .bg(t::alpha(colour(&f), 0.75))
                            .overflow_hidden()
                            .child(div().pl(px(2.)).child(num(
                                c.symbol.clone().unwrap_or_default(),
                                8.5,
                                t::bg0(),
                            )))
                    }),
                ),
            ))
            .child(div().w(px(170.)).child(num(
                format!("{:.0} s · {} calls", total / 1000.0, mine.len()),
                10.0,
                t::dim(),
            )))
    });
    // Totals per function.
    let mut by_function: BTreeMap<String, (usize, f64, u64, f64)> = BTreeMap::new();
    for c in &calls {
        let e = by_function.entry(function_of(c)).or_default();
        e.0 += 1;
        e.1 += ms(c);
        e.2 += c.tokens.unwrap_or(0);
        e.3 += c.usd.unwrap_or(0.0);
    }
    let totals = by_function.into_iter().map(|(f, (n, time, tokens, usd))| {
        div()
            .flex()
            .gap(px(14.))
            .child(div().w(px(10.)).h(px(10.)).bg(colour(&f)))
            .child(div().w(px(160.)).child(num(f, 10.5, t::text())))
            .child(div().w(px(80.)).child(num(format!("{n} calls"), 10.5, t::dim())))
            .child(div().w(px(170.)).child(num(
                format!("{:.1} s, {:.1} s each", time / 1000.0, time / 1000.0 / n.max(1) as f64),
                10.5,
                t::dim(),
            )))
            .child(div().w(px(110.)).child(num(format!("{tokens} tokens"), 10.5, t::dim())))
            .child(num(format!("${usd:.4}"), 10.5, t::dim()))
    });
    let chips = div().flex().flex_wrap().gap(px(6.)).children(
        runs.iter().take(12).enumerate().map(|(i, run)| {
            let on = *run == picked;
            let r = run.clone();
            chip(("flame-run", i), run.clone(), on, None).on_click(cx.listener(
                move |p, _, _, cx| {
                    p.strs.insert("flame_run", r.clone());
                    cx.notify();
                },
            ))
        }),
    );
    div()
        .size_full()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(cap("RUNS WITH MODEL CALLS", 9.0, t::dim()))
        .child(chips)
        .child(cap(
            format!("RUN {picked} · {} CALLS · EACH AGENT'S CALLS END TO END, AS WIDE AS THE TIME THEY TOOK", calls.len()),
            9.5,
            t::dim(),
        ))
        .child(div().flex().flex_col().gap(px(6.)).children(rows))
        .child(div().pt(px(8.)).child(cap("BY FUNCTION", 9.0, t::dim())))
        .child(div().flex().flex_col().gap(px(3.)).children(totals))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use nt_data::proto::agents::LogRow;

    use super::function_of;

    fn call(function: Option<&str>) -> LogRow {
        LogRow {
            at: 0,
            at_ms: 0,
            run: "r".to_owned(),
            pid: 1,
            agent: "a".to_owned(),
            kind: "call".to_owned(),
            symbol: None,
            title: String::new(),
            text: String::new(),
            function: function.map(str::to_owned),
            model: None,
            tokens: None,
            usd: None,
            ms: None,
            error: None,
        }
    }

    #[test]
    fn a_function_is_named_without_its_version() {
        assert_eq!(function_of(&call(Some("read_chart@1"))), "read_chart");
        assert_eq!(function_of(&call(Some("write_lesson"))), "write_lesson");
        assert_eq!(function_of(&call(None)), "?");
    }
}
