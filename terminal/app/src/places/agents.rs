//! The Agents section: on the left the agents, which work by themselves, and the function
//! agents, which answer one typed question; on the right everything about the one picked:
//! what it does, for whom, within what limits, what the user told it, what it was asked and
//! what it cost.

use gpui::{AnyElement, Context, Hsla, div, prelude::*, px, relative};
use norsty_proto::agents::{
    Agent, AgentKind, AgentResult, AgentSettings, CallRow, Detail, FunctionCard, FunctionRow, Link,
    SetArgs, Step,
};
use norsty_proto::methods::{
    AgentsDetail, AgentsFunctions, AgentsSet, Method, RuntimeKill, RuntimeSpawn,
};
use norsty_proto::params::{Named, Nothing};
use norsty_proto::tools::{KillArgs, SpawnArgs, Spawnable};
use norsty_ui::list::{cell, col, list, rest, row};
use norsty_ui::overlay::ToastKind;
use norsty_ui::theme::{self as t, big, cap, num};
use norsty_ui::{Icon, btn, entry, fact, icon, kv, section as heading, slider};
use serde_json::Value;

use super::page::{Page, scroll};

fn state_colour(state: &str) -> Hsla {
    match state {
        "runnable" => t::up_c(),
        "waiting_model" => t::rust(),
        "sleeping" | "blocked" => t::acc(),
        _ => t::faint(),
    }
}

/// Sends the calls to the core one after another and tells how it went: `done` when each
/// was taken, the first error otherwise.
fn control<M: Method<Params: Send + Sync>>(
    calls: Vec<M::Params>,
    done: String,
    cx: &mut Context<Page>,
) {
    let answered = cx.background_spawn(async move {
        calls.iter().try_for_each(|params| {
            let answer = crate::feed::call::<M>(params).recv().map_err(|e| e.to_string())?;
            answer.map(|_| ())
        })
    });
    cx.spawn(async move |this, cx| {
        let answer = answered.await;
        let told = this.update(cx, |p, cx| {
            match answer {
                Ok(()) => {
                    crate::shell::toast(cx, &done, "its row shows it in seconds", ToastKind::Info);
                }
                Err(e) => {
                    crate::shell::toast(cx, "The core did not take it", &e, ToastKind::Warn);
                }
            }
            p.hub.update(cx, |h, _| h.refresh_agents());
        });
        if told.is_err() {
            // The page closed; there is nobody to tell.
        }
    })
    .detach();
}

/// Stop while the agent runs; Start when the Terminal may start it, the watcher on the
/// chart's symbol. Trading is started only at a terminal.
fn button(i: usize, a: &Agent, symbol: String, cx: &mut Context<Page>) -> Option<AnyElement> {
    let name = a.name.clone();
    if a.active() {
        let stop = |pid: &u64| KillArgs { pid: *pid, signal: Some("term".to_owned()) };
        let calls: Vec<KillArgs> = a.pids.iter().map(stop).collect();
        return Some(
            btn(("agent-stop", i), "Stop")
                .small()
                .danger()
                .on_click(cx.listener(move |_, _, _, cx| {
                    control::<RuntimeKill>(calls.clone(), format!("{name}: asked to stop"), cx);
                }))
                .into_any_element(),
        );
    }
    let what = a.spawn?;
    let (label, symbols) = match what {
        Spawnable::Study => ("Start".to_owned(), Vec::new()),
        Spawnable::Watch => (format!("Start on {symbol}"), vec![symbol]),
    };
    let start = SpawnArgs { what, symbols, strategy: None, group: None, every: None };
    Some(
        btn(("agent-start", i), label)
            .small()
            .on_click(cx.listener(move |_, _, _, cx| {
                control::<RuntimeSpawn>(vec![start.clone()], format!("{name} started"), cx);
            }))
            .into_any_element(),
    )
}

/// A result's detail as lines: the name of each part and what it says.
fn lines(name: &str, value: &Value, out: &mut Vec<(String, String)>) {
    let label = || name.replace('_', " ");
    match value {
        Value::Null => {}
        Value::String(text) => out.push((label(), text.clone())),
        Value::Bool(_) | Value::Number(_) => out.push((label(), value.to_string())),
        Value::Array(items) => items.iter().for_each(|item| lines(name, item, out)),
        Value::Object(parts) => parts.iter().for_each(|(part, item)| lines(part, item, out)),
    }
}

fn result_row(i: usize, r: &AgentResult, open: bool, cx: &mut Context<Page>) -> AnyElement {
    let mut told = Vec::new();
    if open {
        lines("result", &r.detail, &mut told);
    }
    let at = r.at_ms / 1000;
    div()
        .id(("agent-result", i))
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(12.))
        .py(px(6.))
        .border_b_1()
        .border_color(t::c(0.05))
        .cursor_pointer()
        .hover(|d| d.bg(t::c(0.04)))
        .on_click(cx.listener(move |p, _, _, cx| {
            p.picked = (p.picked != Some(i)).then_some(i);
            cx.notify();
        }))
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(div().w(px(120.)).flex_shrink_0().child(num(
                    format!("{} {}", t::date(at), t::hm(at)),
                    10.5,
                    t::faint(),
                )))
                .child(div().w(px(60.)).flex_shrink_0().child(num(
                    r.agent.clone(),
                    11.0,
                    t::agent(),
                )))
                .child(div().w(px(90.)).flex_shrink_0().child(num(
                    r.subject.clone(),
                    11.0,
                    t::acc_hi(),
                )))
                .child(div().flex_1().min_w(px(0.)).child(t::body(
                    r.text.clone(),
                    11.5,
                    t::text_a(0.85),
                ))),
        )
        .children(told.into_iter().map(|(name, text)| {
            div()
                .flex()
                .gap(px(12.))
                .pl(px(132.))
                .child(div().w(px(150.)).flex_shrink_0().child(cap(name, 9.0, t::dim())))
                .child(div().flex_1().min_w(px(0.)).child(t::body(text, 11.0, t::text_a(0.75))))
        }))
        .into_any_element()
}

/// The page keeps an answer an agent: `what:agent`.
fn key(what: &str, agent: &str) -> &'static str {
    norsty_ui::intern(&format!("{what}:{agent}"))
}

fn title(text: String, about: &'static str, colour: Hsla) -> gpui::Div {
    div()
        .px(px(12.))
        .pt(px(14.))
        .pb(px(8.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(cap(text, 10.0, colour))
        .child(t::body(about, 9.5, t::faint()))
}

/// The agents, then the function agents, on the left.
fn names(p: &Page, open: &str, cx: &mut Context<Page>) -> AnyElement {
    let agents = p.h(cx).agents.clone();
    let functions = p.read::<Vec<FunctionRow>>("functions");
    let functions = functions.as_deref().map(Vec::as_slice).unwrap_or_default();
    let page = cx.entity();
    let choose = |name: &str| {
        let (name, page) = (name.to_owned(), page.clone());
        move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
            page.update(cx, |p, cx| {
                p.hub.update(cx, |h, _| h.agent.clone_from(&name));
                p.forget(key("detail", &name));
                p.nums.clear();
                p.picked = None;
                p.sub = 0;
                cx.notify();
            });
        }
    };
    let big_ones: Vec<AnyElement> = agents
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let state = (a.state.replace('_', " ").into(), state_colour(&a.state));
            entry(("agent", i), &a.name, &a.description, Some(state), t::agent(), a.name == open)
                .on_click(choose(&a.name))
                .into_any_element()
        })
        .collect();
    let small_ones: Vec<AnyElement> = functions
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let on = f.name == open;
            div()
                .id(("function", i))
                .mx(px(8.))
                .mb(px(6.))
                .p(px(8.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .border_1()
                .border_color(t::alpha(t::rust(), if on { 0.8 } else { 0.2 }))
                .bg(t::alpha(t::rust(), if on { 0.12 } else { 0.03 }))
                .cursor_pointer()
                .hover(|d| d.bg(t::alpha(t::rust(), 0.09)))
                .on_click(choose(&f.name))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(num("fn", 10.0, t::mvp()))
                        .child(num(f.name.clone(), 12.0, t::text()))
                        .child(div().flex_1())
                        .when(f.answers > 0, |d| {
                            d.child(num(format!("{} kept", f.answers), 9.0, t::faint()))
                        }),
                )
                .child(num(format!("{} → {}", f.input, f.output), 10.0, t::rust()))
                .into_any_element()
        })
        .collect();
    div()
        .id("agent-names")
        .w(px(290.))
        .flex_shrink_0()
        .h_full()
        .overflow_y_scroll()
        .border_r_1()
        .border_color(t::c(0.1))
        .child(title(
            format!("AGENTS · {}", big_ones.len()),
            "They have a goal and decide what to do next",
            t::agent(),
        ))
        .children(big_ones)
        .child(title(
            format!("FUNCTION AGENTS · {}", small_ones.len()),
            "Typed question in, typed answer out; code calls them like a function",
            t::rust(),
        ))
        .children(small_ones)
        .into_any_element()
}

fn figures(items: Vec<(&'static str, String)>) -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .gap(px(30.))
        .children(items.into_iter().map(|(name, value)| kv(name, value, t::text())))
}

/// What an agent does in order; a step a function agent does opens that function.
fn steps(steps: &[Step]) -> gpui::Div {
    div().flex().flex_col().children(steps.iter().enumerate().map(|(i, step)| {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .py(px(5.))
            .border_b_1()
            .border_color(t::c(0.05))
            .child(num(format!("{}", i + 1), 11.0, t::agent()))
            .child(div().flex_1().min_w(px(0.)).child(t::body(
                step.what.clone(),
                12.0,
                t::text_a(0.88),
            )))
            .children(step.function.as_ref().map(|f| {
                let name = f.clone();
                norsty_ui::chip(("step-function", i), format!("fn {f}"), false, Some(t::rust()))
                    .on_click(move |_, w, cx| crate::shell::open_agent(cx, &name, w))
            }))
    }))
}

/// What a link leads to.
#[derive(Debug, Clone, Copy)]
enum Leads {
    Strategy,
    Agent,
}

fn links(id: &'static str, links: &[Link], to: Leads, none: &'static str) -> AnyElement {
    if links.is_empty() {
        return t::body(none, 11.0, t::text_a(0.6)).into_any_element();
    }
    let colour = match to {
        Leads::Strategy => t::mvp(),
        Leads::Agent => t::agent(),
    };
    div()
        .flex()
        .flex_col()
        .children(links.iter().enumerate().map(|(i, link)| {
            let name = link.name.clone();
            div()
                .id((id, i))
                .flex()
                .gap(px(12.))
                .py(px(5.))
                .border_b_1()
                .border_color(t::c(0.05))
                .cursor_pointer()
                .hover(|d| d.bg(t::c(0.05)))
                .child(div().w(px(150.)).flex_shrink_0().child(num(name.clone(), 11.5, colour)))
                .child(div().flex_1().min_w(px(0.)).child(t::body(
                    link.why.clone(),
                    11.5,
                    t::text_a(0.8),
                )))
                .on_click(move |_, w, cx| match to {
                    Leads::Strategy => crate::shell::open_strategy(cx, &name, w),
                    Leads::Agent => crate::shell::open_agent(cx, &name, w),
                })
        }))
        .into_any_element()
}

/// The words of a type in a JSON schema.
fn type_of(field: &Value, whole: &Value) -> String {
    if let Some(name) = field["$ref"].as_str().and_then(|r| r.rsplit('/').next()) {
        let of = &whole["$defs"][name];
        let words: Vec<&str> = of["oneOf"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|one| one["const"].as_str())
            .chain(of["enum"].as_array().into_iter().flatten().filter_map(Value::as_str))
            .collect();
        return if words.is_empty() { name.to_owned() } else { words.join(" | ") };
    }
    match (&field["type"], field["format"].as_str()) {
        (Value::String(kind), _) if kind == "array" => {
            format!("list of {}", type_of(&field["items"], whole))
        }
        (Value::String(kind), Some("double")) if kind == "number" => "f64".to_owned(),
        (Value::String(_), Some(format)) => match format {
            "int32" => "i32".to_owned(),
            "uint" => "usize".to_owned(),
            other => other.to_owned(),
        },
        (Value::String(kind), None) => kind.clone(),
        (Value::Array(kinds), _) => {
            let kinds: Vec<&str> = kinds.iter().filter_map(Value::as_str).collect();
            kinds.join(" or ")
        }
        _ => "any".to_owned(),
    }
}

/// One side of a function's signature: the fields of its type and those of the types inside.
fn fields(side: &'static str, name: &str, schema: &Value) -> gpui::Div {
    let table = |title: String, of: &Value| {
        let rows = of["properties"].as_object().into_iter().flatten().map(|(name, field)| {
            div()
                .flex()
                .gap(px(10.))
                .py(px(4.))
                .border_b_1()
                .border_color(t::c(0.05))
                .child(div().w(px(170.)).flex_shrink_0().child(num(name.clone(), 11.0, t::text())))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .child(t::body(type_of(field, schema), 11.0, t::rust()))
                        .children(
                            field["description"]
                                .as_str()
                                .map(|said| t::body(said.to_owned(), 10.5, t::text_a(0.65))),
                        ),
                )
        });
        div()
            .flex()
            .flex_col()
            .child(div().pt(px(6.)).child(num(title, 12.0, t::rust())))
            .children(rows.collect::<Vec<_>>())
    };
    let inside = schema["$defs"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, of)| of["properties"].is_object())
        .map(|(name, of)| table(name.clone(), of));
    norsty_ui::card(t::rust())
        .flex_1()
        .min_w(px(0.))
        .child(cap(side, 9.5, t::dim()))
        .child(table(name.to_owned(), schema))
        .children(inside.collect::<Vec<_>>())
}

/// A function's signature, its types and the prompt that gives it its role.
fn function(name: &str, card: &FunctionCard) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .gap(px(14.))
                .child(fields("IT IS GIVEN", &card.input, &card.input_schema))
                .child(fields("IT MUST ANSWER", &card.output, &card.output_schema)),
        )
        .child(heading("Its role"))
        .child(t::body(card.prompt.clone(), 12.0, t::text_a(0.88)))
        .child(heading("Its exam"))
        .children(card.golden.iter().map(|case| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon(Icon::Check, 11.0, t::rust()))
                .child(t::body(case.clone(), 11.5, t::text_a(0.85)))
        }))
        .child(num(format!("$ norsty lfn golden {name}"), 10.0, t::faint()))
}

/// A setting as a slider: its name in the core, its caption, its ends, step and usual value.
type Turn = (&'static str, &'static str, f64, f64, f64, f64);

const TURNS: [Turn; 3] = [
    ("usd_per_day", "dollars a day", 0.0, 50.0, 1.0, 5.0),
    ("in_flight", "model calls at once", 1.0, 8.0, 1.0, 2.0),
    ("every", "seconds between looks", 10.0, 1800.0, 10.0, 60.0),
];

fn kept_turn(settings: &AgentSettings, name: &str) -> Option<f64> {
    match name {
        "usd_per_day" => settings.usd_per_day,
        "in_flight" => settings.in_flight.map(f64::from),
        "every" => settings.every.map(|seconds| seconds as f64),
        _ => None,
    }
}

/// What the user sets: the sliders it takes and the words added to its prompts.
fn settings(p: &mut Page, d: &Detail, cx: &mut Context<Page>) -> AnyElement {
    let words_key = key("words", &d.name);
    let hint = "Your words to it, added to its prompt";
    let field = p.input(words_key, hint, &d.settings.instructions, cx);
    field.update(cx, |field, _| field.multiline = true);
    let words = p.text(words_key);
    let turned: Vec<(Turn, f64)> = TURNS
        .into_iter()
        .filter(|turn| d.takes.iter().any(|name| name == turn.0))
        .map(|turn| {
            let kept = kept_turn(&d.settings, turn.0).unwrap_or(turn.5);
            (turn, p.num(turn.0, kept))
        })
        .collect();
    let changed = words != d.settings.instructions
        || turned.iter().any(|(turn, value)| {
            (kept_turn(&d.settings, turn.0).unwrap_or(turn.5) - value).abs() > f64::EPSILON
        });
    let value = |name: &str| turned.iter().find(|(turn, _)| turn.0 == name).map(|(_, v)| *v);
    let set = SetArgs {
        name: d.name.clone(),
        settings: AgentSettings {
            instructions: words,
            usd_per_day: value("usd_per_day"),
            in_flight: value("in_flight").map(|v| v as u32),
            every: value("every").map(|v| v as u64),
        },
    };
    let talks = d.kind == AgentKind::Function || d.steps.iter().any(|s| s.function.is_some());
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .children(turned.iter().map(|&((name, caption, least, most, step, _), value)| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().w(px(170.)).flex_shrink_0().child(t::body(
                    caption,
                    11.5,
                    t::text_a(0.8),
                )))
                .child(div().flex_1().child(slider(
                    name,
                    value,
                    least,
                    most,
                    step,
                    cx.listener(move |p, v: &f64, _, cx| {
                        p.nums.insert(name, v.clamp(least, most));
                        cx.notify();
                    }),
                )))
                .child(div().w(px(50.)).flex_shrink_0().child(num(
                    format!("{value:.0}"),
                    12.0,
                    t::text(),
                )))
        }))
        .when(talks, |el| el.child(field))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(btn("save-agent", "Save").call().disabled(!changed).on_click(cx.listener(
                    move |p, _, _, cx| {
                        p.fetch::<AgentsSet>("agent-saved", &set, cx);
                    },
                )))
                .when(talks, |el| {
                    el.child(t::body(
                        match d.kind {
                            AgentKind::Function => "With other words every answer is asked anew.",
                            AgentKind::Agent => "For the functions it calls, from its next start.",
                        },
                        10.5,
                        t::faint(),
                    ))
                }),
        )
        .into_any_element()
}

/// The first words of a JSON value on one line.
fn short(value: &Value) -> String {
    let text: String = match value {
        Value::Object(parts) => parts
            .iter()
            .map(|(name, part)| match part {
                Value::String(text) => format!("{name}: {text}"),
                Value::Array(items) => format!("{name}: {} items", items.len()),
                Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => {
                    format!("{name}: {part}")
                }
            })
            .collect::<Vec<_>>()
            .join(" · "),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            value.to_string()
        }
    };
    text.chars().take(170).collect()
}

/// The newest questions and answers; a click opens both whole.
fn calls(p: &Page, calls: &[CallRow], cx: &mut Context<Page>) -> AnyElement {
    if calls.is_empty() {
        return t::body("Nothing asked yet.", 11.0, t::text_a(0.6)).into_any_element();
    }
    let open = p.sub.checked_sub(1);
    div()
        .flex()
        .flex_col()
        .children(calls.iter().enumerate().map(|(i, call)| {
            let on = open == Some(i);
            let answer = call.output.as_ref().map_or_else(|| "failed".to_owned(), short);
            let whole = |value: &Value| {
                serde_json::to_string_pretty(value).unwrap_or_else(|e| e.to_string())
            };
            div()
                .id(("call", i))
                .py(px(5.))
                .border_b_1()
                .border_color(t::c(0.05))
                .cursor_pointer()
                .hover(|d| d.bg(t::c(0.04)))
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.sub = if p.sub == i + 1 { 0 } else { i + 1 };
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .child(div().w(px(110.)).flex_shrink_0().child(num(
                            format!("{} {}", t::day(call.at_ms / 1000), t::hm(call.at_ms / 1000)),
                            10.0,
                            t::faint(),
                        )))
                        .child(div().w(px(120.)).flex_shrink_0().child(num(
                            call.function.split('@').next().unwrap_or_default().to_owned(),
                            10.5,
                            t::rust(),
                        )))
                        .child(div().flex_1().min_w(px(0.)).overflow_hidden().child(t::body(
                            answer,
                            11.0,
                            t::text_a(0.85),
                        )))
                        .child(num(
                            format!("{:.1}s ${:.4}", call.ms as f64 / 1000.0, call.usd),
                            10.0,
                            t::faint(),
                        )),
                )
                .when(on, |d| {
                    let side = |name: &'static str, text: String| {
                        div().flex_1().min_w(px(0.)).child(cap(name, 9.0, t::dim())).child(
                            div()
                                .font_family(norsty_ui::code::FACE)
                                .text_size(px(10.5 * t::scale()))
                                .text_color(t::text_a(0.8))
                                .child(text),
                        )
                    };
                    let answer = call.output.as_ref().map_or_else(|| "failed".to_owned(), whole);
                    d.child(
                        div()
                            .flex()
                            .gap(px(20.))
                            .p(px(10.))
                            .child(side("ASKED", whole(&call.input)))
                            .child(side("ANSWERED", answer)),
                    )
                })
        }))
        .into_any_element()
}

fn runs(d: &Detail) -> gpui::Div {
    list(
        &[col("started", 150.), col("took", 80.), col("calls", 60.), rest("asked for")],
        d.runs.iter().map(|run| {
            let took = run.ended_ms.map_or_else(
                || "—".to_owned(),
                |end| t::left((end - run.started_ms).max(0) / 1000),
            );
            let at = run.started_ms / 1000;
            row([
                cell(format!("{} {}", t::date(at), t::hm(at)), t::dim()),
                cell(took, t::dim()),
                cell(run.calls.to_string(), t::text()),
                cell(short(&run.what), t::text_a(0.75)),
            ])
        }),
    )
}

/// Everything about the one picked.
fn detail(p: &mut Page, d: &Detail, cx: &mut Context<Page>) -> AnyElement {
    let hub = p.h(cx);
    let (symbol, live) =
        (hub.symbol.clone(), hub.agents.iter().find(|a| a.name == d.name).cloned());
    let found: Vec<AgentResult> =
        hub.views.results.iter().filter(|r| r.agent == d.name).cloned().collect();
    let colour = match d.kind {
        AgentKind::Agent => t::agent(),
        AgentKind::Function => t::rust(),
    };
    let picked = p.picked;
    let found: Vec<AnyElement> =
        found.iter().enumerate().map(|(i, r)| result_row(i, r, picked == Some(i), cx)).collect();
    let control = live.as_ref().and_then(|a| button(0, a, symbol, cx));
    let spent: f64 = d.calls.iter().map(|c| c.usd).fold(0.0, |all, usd| all + usd);
    let mean = |of: fn(&CallRow) -> f64| {
        d.calls.iter().map(of).fold(0.0, |all, x| all + x) / d.calls.len().max(1) as f64
    };
    let top = match (&live, &d.function) {
        (Some(a), _) => figures(vec![
            ("state", a.state.replace('_', " ")),
            ("spent today", format!("${:.2}", a.usd_today)),
            ("spent in all", format!("${:.2}", a.usd)),
            ("model calls", a.calls.to_string()),
            ("runs", a.runs.to_string()),
            ("last run", a.last_ms.map_or_else(|| "never".to_owned(), |ms| t::ago(ms / 1000))),
        ]),
        (None, Some(card)) => figures(vec![
            ("model", card.model.clone()),
            ("version", card.version.to_string()),
            ("newest answers", d.calls.len().to_string()),
            ("they cost", format!("${spent:.3}")),
            ("an answer takes", format!("{:.1}s", mean(|c| c.ms as f64 / 1000.0))),
            ("input", if card.untrusted { "untrusted" } else { "made by code" }.to_owned()),
        ]),
        (None, None) => div(),
    };
    let signature = d.function.as_ref().map(|card| {
        norsty_ui::code::snippet(
            &format!("fn {}(input: {}) -> {}", d.name, card.input, card.output),
            15.0,
        )
    });
    let head = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(icon(
            match d.kind {
                AgentKind::Agent => Icon::Agent,
                AgentKind::Function => Icon::Brain,
            },
            20.0,
            colour,
        ))
        .when(signature.is_none(), |el| el.child(big(d.name.to_uppercase(), 20.0, t::text())))
        .children(signature)
        .child(norsty_ui::chip(
            "kind",
            match d.kind {
                AgentKind::Agent => "agent",
                AgentKind::Function => "function agent",
            },
            false,
            Some(colour),
        ))
        .child(div().flex_1())
        .children(control);
    let limits = div()
        .flex()
        .flex_col()
        .children(d.limits.iter().map(|(name, value)| fact(name.clone(), value.clone(), t::text())))
        .when(d.kind == AgentKind::Agent, |el| {
            let may = if d.capabilities.is_empty() {
                "nothing but its functions".to_owned()
            } else {
                d.capabilities.join(", ")
            };
            el.child(fact("it may use", may, t::up_c()))
        })
        .when(d.kind == AgentKind::Function, |el| {
            el.child(fact("it may use", "no tools at all: text in, text out", t::up_c()))
        })
        .when(!d.never.is_empty(), |el| {
            el.child(fact("it never", d.never.join("; "), t::down_c()))
        });
    let own = settings(p, d, cx);
    let wide = div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .when(!d.steps.is_empty(), |el| el.child(heading("What it does")).child(steps(&d.steps)))
        .children(d.function.as_ref().map(|card| function(&d.name, card)))
        .when(!found.is_empty(), |el| {
            el.child(heading(format!("What it found · {}", found.len()))).children(found)
        })
        .child(heading("Its newest questions and answers"))
        .child(calls(p, &d.calls, cx))
        .when(!d.runs.is_empty(), |el| el.child(heading("Its runs")).child(runs(d)));
    let who = match d.kind {
        AgentKind::Agent => "Strategies it works with",
        AgentKind::Function => "Strategies that ask it",
    };
    let narrow = div()
        .w(relative(0.27))
        .min_w(px(400.))
        .max_w(px(640.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(heading(who))
        .child(links("its-strategy", &d.strategies, Leads::Strategy, "None."))
        .when(d.kind == AgentKind::Function, |el| {
            el.child(heading("Agents that call it")).child(links(
                "its-caller",
                &d.callers,
                Leads::Agent,
                "None: only strategies do.",
            ))
        })
        .child(heading("Usual limits"))
        .child(limits)
        .child(heading("Your settings"))
        .child(own);
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(head)
        .child(t::body(d.about.clone(), 13.0, t::text_a(0.88)))
        .children(live.map(|a| num(format!("$ {}", a.start), 10.0, t::faint())))
        .child(top)
        .child(div().flex().gap(px(28.)).child(wide).child(narrow))
        .into_any_element()
}

/// The Agents section.
pub fn section(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let open = p.h(cx).agent.clone();
    p.fetch_once::<AgentsFunctions>("functions", &Nothing {}, cx);
    let name = key("detail", &open);
    p.fetch_once::<AgentsDetail>(name, &Named { name: open.clone() }, cx);
    match p.take::<Nothing>("agent-saved") {
        Some(Ok(_)) => {
            crate::shell::toast(cx, "Saved", &open, ToastKind::Ok);
            p.fetch::<AgentsDetail>(name, &Named { name: open.clone() }, cx);
        }
        Some(Err(why)) => crate::shell::toast(cx, "Not saved", &why, ToastKind::Warn),
        None => {}
    }
    let body = match p.read::<Detail>(name) {
        Some(d) => detail(p, &d, cx),
        None => {
            let word = p.failed(name).unwrap_or("reading…").to_owned();
            norsty_ui::waiting(word).into_any_element()
        }
    };
    div()
        .size_full()
        .flex()
        .child(names(p, &open, cx))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .flex()
                .flex_col()
                .child(scroll("agent", div().p(px(6.)).child(body))),
        )
        .into_any_element()
}
