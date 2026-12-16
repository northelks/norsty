//! A program's reader window (plan R8, the DSL reader): the program as the agent wrote it,
//! highlighted by the DSL's own classes, the checker's state, the gates it went through
//! with their outcome, its versions, the diff from the version it changed, and on the open
//! symbol where its rules fired (the decision journal). Read only: a program is changed by
//! talking to an agent, never here. Over `norsty data program NAME SYMBOL`.

use gpui::{AnyElement, Context, Hsla, Window, div, prelude::*, px};
use nt_data::proto::programs::{Changes, Fired, GateRow, Outcome, ProgramView};
use nt_kit::theme::{self as t, big, cap, num};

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
fn text(pieces: &[(String, String)]) -> AnyElement {
    let mut lines: Vec<Vec<(String, Hsla)>> = vec![Vec::new()];
    for (class, s) in pieces {
        let class = class.as_str();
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
pub(crate) fn latest_gates(rows: &[GateRow]) -> Vec<&GateRow> {
    let mut out: Vec<&GateRow> = Vec::new();
    for g in rows {
        match out.iter_mut().find(|o| o.gate == g.gate) {
            Some(slot) => *slot = g,
            None => out.push(g),
        }
    }
    out
}

pub(crate) fn outcome_colour(outcome: Outcome) -> Hsla {
    match outcome {
        Outcome::Passed => t::up_c(),
        Outcome::Failed => t::down_c(),
        Outcome::Pending => t::dim(),
    }
}

pub(crate) const fn outcome_name(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Passed => "passed",
        Outcome::Failed => "failed",
        Outcome::Pending => "pending",
    }
}

fn gates(rows: &[GateRow]) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(cap("GATES", 9.0, t::faint()))
        .children(latest_gates(rows).into_iter().map(|g| {
            // A gate's details are its own shape; the simulation's carry its measure.
            let m = &g.details["measure"];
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
                .child(div().w(px(110.)).child(num(g.gate.name(), 11.0, t::text())))
                .child(div().w(px(80.)).child(num(
                    outcome_name(g.outcome),
                    11.0,
                    outcome_colour(g.outcome),
                )))
                .child(num(figures, 10.5, t::dim()))
        }))
        .into_any_element()
}

fn diff(lines: Option<&[(String, String)]>) -> AnyElement {
    let Some(lines) = lines else {
        return cap("the first version: no diff", 9.5, t::faint()).into_any_element();
    };
    div()
        .flex()
        .flex_col()
        .child(cap("FROM THE VERSION IT CHANGED", 9.0, t::faint()))
        .children(lines.iter().filter(|(mark, _)| mark != "=").map(|(mark, line)| {
            let (mark, c) = if mark == "+" { ("+", t::up_c()) } else { ("-", t::down_c()) };
            num(format!("{mark} {line}"), 11.0, c)
        }))
        .into_any_element()
}

/// What changed from the parent by meaning: each part that went, came or changed; or that
/// the rules are the same and only the text moved.
fn changes(v: Option<&Changes>) -> Option<AnyElement> {
    let v = v?;
    let head = format!("WHAT CHANGED IN THE RULES · distance {:.2}", v.distance);
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(cap(head, 9.0, t::faint()))
            .when(v.same_rules, |d| {
                d.child(num("the same rules: only names, order or comments moved", 11.0, t::dim()))
            })
            .children(v.parts.iter().map(|change| {
                let side = |text: &Option<String>, mark: &str, c| {
                    text.as_ref().map(|text| num(format!("{mark} {text}"), 11.0, c))
                };
                div()
                    .flex()
                    .gap(px(10.))
                    .child(div().w(px(90.)).flex_shrink_0().child(num(
                        change.part.clone(),
                        11.0,
                        t::acc_hi(),
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .children(side(&change.was, "-", t::down_c()))
                            .children(side(&change.now, "+", t::up_c())),
                    )
            }))
            .into_any_element(),
    )
}

fn fired(rows: &[Fired]) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(cap("WHERE ITS RULES FIRED ON THE SYMBOL (NEWEST FIRST)", 9.0, t::faint()))
        .children(rows.iter().map(|s| {
            div()
                .flex()
                .gap(px(10.))
                .child(div().w(px(90.)).child(num(
                    s.date.clone().unwrap_or_default(),
                    10.5,
                    t::dim(),
                )))
                .child(num(
                    s.notes.join(" · "),
                    10.5,
                    if s.target.is_none() { t::text_a(0.7) } else { t::acc_hi() },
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
    let answer = p.read::<ProgramView>("program");
    let body: AnyElement = if let Some(e) = p.failed("program") {
        cap(e.to_string(), 11.0, t::down_c()).into_any_element()
    } else if let Some(v) = answer {
        let pr = &v.program;
        let ok = v.check.ok;
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(12.))
                    .child(big(format!("{}@{}", pr.name, pr.version), 18.0, t::text()))
                    .child(cap(format!("by {}", pr.author), 10.0, t::dim()))
                    .child(num(
                        if ok { "✓ checks" } else { "✕ does not check" },
                        11.0,
                        if ok { t::up_c() } else { t::down_c() },
                    )),
            )
            .child(t::body(format!("thesis: {}", pr.thesis), 11.0, t::text_a(0.85)))
            .child(text(&v.pieces))
            .children(v.check.rendered.as_ref().map(|r| num(r.clone(), 11.0, t::down_c())))
            .child(gates(&v.gates))
            .children(changes(v.changes.as_ref()))
            .child(diff(v.diff.as_deref()))
            .child(cap(
                format!(
                    "VERSIONS: {}",
                    v.versions
                        .iter()
                        .map(|x| format!("v{}", x.version))
                        .collect::<Vec<_>>()
                        .join(" · ")
                ),
                9.0,
                t::faint(),
            ))
            .child(fired(v.fired.as_deref().unwrap_or_default()))
            .into_any_element()
    } else {
        cap("reading the program…", 11.0, t::dim()).into_any_element()
    };
    div().size_full().flex().flex_col().child(scroll("program-body", body)).into_any_element()
}
