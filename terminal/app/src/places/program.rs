//! A program's reader window (plan R8, the DSL reader): the program as the agent wrote it,
//! highlighted by the DSL's own classes, the checker's state, the gates it went through
//! with their outcome, its versions, the diff from the version it changed, and on the open
//! symbol where its rules fired (the decision journal). Read only: a program is changed by
//! talking to an agent, never here. Over `norsty data program NAME SYMBOL`.

use gpui::{AnyElement, Context, Hsla, Window, div, prelude::*, px};
use nt_kit::theme::{self as t, big, cap, num};
use serde_json::Value;

use super::Arg;
use super::page::{Page, scroll};

fn colour(class: &str) -> Hsla {
    match class {
        "block" => t::acc_hi(),
        "head" => t::acc(),
        "number" => t::info(),
        "kind" => t::up_c(),
        "str" => t::text(),
        "comment" => t::faint(),
        "paren" => t::c(0.35),
        _ => t::text_a(0.85),
    }
}

/// The text as lines of coloured pieces.
fn text(pieces: &[Value]) -> AnyElement {
    let mut lines: Vec<Vec<(String, Hsla)>> = vec![Vec::new()];
    for piece in pieces {
        let (class, s) = (piece[0].as_str().unwrap_or(""), piece[1].as_str().unwrap_or(""));
        for (i, part) in s.split('\n').enumerate() {
            if i > 0 {
                lines.push(Vec::new());
            }
            if !part.is_empty()
                && let Some(line) = lines.last_mut()
            {
                line.push((part.replace(' ', "\u{00a0}"), colour(class)));
            }
        }
    }
    div()
        .flex()
        .flex_col()
        .p(px(10.))
        .bg(t::c(0.03))
        .border_1()
        .border_color(t::c(0.1))
        .children(lines.into_iter().enumerate().map(|(n, parts)| {
            div()
                .flex()
                .child(div().w(px(30.)).child(num(format!("{}", n + 1), 10.5, t::faint())))
                .children(parts.into_iter().map(|(s, c)| num(s, 12.0, c)))
        }))
        .into_any_element()
}

/// The store keeps every outcome of a gate in order (shadow: pending, then passed); the
/// reader shows the last one of each gate, in the order the gates were first reached.
fn latest_gates(v: &Value) -> Vec<&Value> {
    let mut out: Vec<&Value> = Vec::new();
    for g in v.as_array().into_iter().flatten() {
        match out.iter_mut().find(|o| o["gate"] == g["gate"]) {
            Some(slot) => *slot = g,
            None => out.push(g),
        }
    }
    out
}

fn gates(v: &Value) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(cap("GATES", 9.0, t::faint()))
        .children(latest_gates(v).into_iter().map(|g| {
            let outcome = g["outcome"].as_str().unwrap_or("");
            let c = match outcome {
                "passed" => t::up_c(),
                "failed" => t::down_c(),
                _ => t::dim(),
            };
            let m = &g["details"]["measure"];
            let figures = if m.is_object() {
                format!(
                    "{} trades · Sharpe {:.3}/day · drawdown {:.1}% (SPY {:.1}%)",
                    m["trades"],
                    m["sharpe"].as_f64().unwrap_or(0.0),
                    m["max_drawdown"].as_f64().unwrap_or(0.0) * 100.0,
                    m["spy_max_drawdown"].as_f64().unwrap_or(0.0) * 100.0
                )
            } else {
                String::new()
            };
            div()
                .flex()
                .gap(px(10.))
                .child(div().w(px(110.)).child(num(
                    g["gate"].as_str().unwrap_or("").to_owned(),
                    11.0,
                    t::text(),
                )))
                .child(div().w(px(80.)).child(num(outcome.to_owned(), 11.0, c)))
                .child(num(figures, 10.5, t::dim()))
        }))
        .into_any_element()
}

fn diff(v: &Value) -> AnyElement {
    let Some(lines) = v.as_array() else {
        return cap("the first version: no diff", 9.5, t::faint()).into_any_element();
    };
    div()
        .flex()
        .flex_col()
        .child(cap("FROM THE VERSION IT CHANGED", 9.0, t::faint()))
        .children(lines.iter().filter(|l| l[0] != "=").map(|l| {
            let (mark, c) = if l[0] == "+" { ("+", t::up_c()) } else { ("-", t::down_c()) };
            num(format!("{mark} {}", l[1].as_str().unwrap_or("")), 11.0, c)
        }))
        .into_any_element()
}

fn fired(v: &Value) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(cap("WHERE ITS RULES FIRED ON THE SYMBOL (NEWEST FIRST)", 9.0, t::faint()))
        .children(v.as_array().into_iter().flatten().map(|s| {
            let notes: Vec<String> = s["notes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|n| n.as_str().map(str::to_owned))
                .collect();
            div()
                .flex()
                .gap(px(10.))
                .child(div().w(px(90.)).child(num(
                    s["date"].as_str().unwrap_or("").to_owned(),
                    10.5,
                    t::dim(),
                )))
                .child(num(
                    notes.join(" · "),
                    10.5,
                    if s["target"].is_null() { t::text_a(0.7) } else { t::acc_hi() },
                ))
        }))
        .into_any_element()
}

pub fn program(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let name = match &p.arg {
        Some(Arg::Symbol(n)) => n.clone(),
        _ => return cap("open a program from Lab → Programs", 11.0, t::dim()).into_any_element(),
    };
    let sym = p.h(cx).symbol.clone();
    let key = format!("{name}:{sym}");
    if p.strs.get("program_for").map(String::as_str) != Some(key.as_str()) && !p.busy("program") {
        p.strs.insert("program_for", key);
        p.data.remove("program");
        p.fetch("program", vec!["program".into(), name, sym], cx);
    }
    let body: AnyElement = if let Some(e) = p.failed("program") {
        cap(e.to_string(), 11.0, t::down_c()).into_any_element()
    } else if let Some(v) = p.got("program") {
        let pr = &v["program"];
        let pieces = v["pieces"].as_array().cloned().unwrap_or_default();
        let ok = v["check"]["ok"] == true;
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(12.))
                    .child(big(
                        format!("{}@{}", pr["name"].as_str().unwrap_or(""), pr["version"]),
                        18.0,
                        t::text(),
                    ))
                    .child(cap(
                        format!("by {}", pr["author"].as_str().unwrap_or("")),
                        10.0,
                        t::dim(),
                    ))
                    .child(num(
                        if ok { "✓ checks" } else { "✕ does not check" },
                        11.0,
                        if ok { t::up_c() } else { t::down_c() },
                    )),
            )
            .child(t::body(
                format!("thesis: {}", pr["thesis"].as_str().unwrap_or("")),
                11.0,
                t::text_a(0.85),
            ))
            .child(text(&pieces))
            .children(v["check"]["rendered"].as_str().map(|r| num(r.to_owned(), 11.0, t::down_c())))
            .child(gates(&v["gates"]))
            .child(diff(&v["diff"]))
            .child(cap(
                format!(
                    "VERSIONS: {}",
                    v["versions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|x| format!("v{}", x["version"]))
                        .collect::<Vec<_>>()
                        .join(" · ")
                ),
                9.0,
                t::faint(),
            ))
            .child(fired(&v["fired"]))
            .into_any_element()
    } else {
        cap("reading the program…", 11.0, t::dim()).into_any_element()
    };
    div().size_full().flex().flex_col().child(scroll("program-body", body)).into_any_element()
}
