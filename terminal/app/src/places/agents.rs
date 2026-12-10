//! The Agents section (2026-12-09: the Lab and the Agents in one). Overview: every agent
//! with what it has done, the programs on their way through the gates, the theses' score
//! and the live log. Processes: the runtime's host as a process table (htop) with signals,
//! and the journal's runs. Log: every thing the agents did, filtered. Programs: the agents'
//! programs with their gates, a click reads the code. Theses: what the researchers said and
//! what the auditor learned. Tools: the research tools (simulation, scenarios, shadow,
//! search, atlas, ladder, ledger, evals, memory). And the agent's own window.

use gpui::{AnyElement, Context, Hsla, Window, div, prelude::*, px, relative};
use nt_kit::theme::{self as t, big, cap, num};
use nt_kit::{btn, chip, segmented};
use serde_json::Value;

use super::Arg;
use super::page::{Page, page_tabs, scroll};
use crate::hub::AgentInfo;

const TABS: [&str; 6] = ["Overview", "Processes", "Log", "Programs", "Theses", "Tools"];
const TOOLS: [&str; 9] =
    ["Simulation", "Scenarios", "Shadow", "Search", "Atlas", "Ladder", "Ledger", "Evals", "Memory"];
const TOOL_ASKS: [&str; 9] =
    ["sim", "scenarios", "shadow", "search", "atlas", "ladder", "ledger", "evals", "memory"];
/// The gates a program passes, in order, before it may trade on paper.
const GATES: [&str; 7] =
    ["checker", "scenarios", "simulation", "held-out", "emulator", "shadow", "paper"];
const LOG_KINDS: [&str; 6] = ["All", "Readings", "Lessons", "Programs", "Memory", "Runtime"];

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_owned()
}

fn ago_ms(ms: i64) -> String {
    t::ago(ms / 1000)
}

fn thousands(v: u64) -> String {
    if v >= 1_000_000 {
        format!("{:.1}M", v as f64 / 1e6)
    } else if v >= 1000 {
        format!("{:.1}k", v as f64 / 1e3)
    } else {
        v.to_string()
    }
}

/// The colour of a process state.
fn state_colour(state: &str) -> Hsla {
    match state {
        "running" | "runnable" => t::up_c(),
        "waiting_model" => t::info(),
        "sleeping" | "blocked" => t::acc(),
        "stopped" => t::faint(),
        _ => t::dim(),
    }
}

/// Whether a process or a log row's agent name belongs to the agent kind `key`.
pub(crate) fn belongs(key: &str, name: &str) -> bool {
    let prefix = match key {
        "writer" => "write ",
        "analyst" => "analyse ",
        "atlas" => "research atlas",
        "shadow" => "shadow ",
        "watcher" => "watch",
        other => return name == other,
    };
    name.starts_with(prefix)
}

/// A dot in a state's colour; it glows when the agent runs.
fn dot(c: Hsla, on: bool) -> gpui::Div {
    div().size(px(8.)).rounded_full().bg(c).when(on, |d| {
        d.shadow(vec![gpui::BoxShadow {
            color: t::alpha(c, 0.6),
            offset: gpui::point(px(0.), px(0.)),
            blur_radius: px(6.),
            spread_radius: px(1.),
            inset: false,
        }])
    })
}

/// A box of a section with a title over it.
fn panel(title: impl Into<gpui::SharedString>, right: Option<AnyElement>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(10.))
        .border_1()
        .border_color(t::c(0.1))
        .bg(t::c(0.02))
        .child(
            div()
                .flex()
                .items_center()
                .child(cap(title, 10.0, t::acc_hi()))
                .child(div().flex_1())
                .children(right),
        )
}

/// One number of the strip on top.
fn kpi(label: &str, value: String, sub: String, c: Hsla) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(1.))
        .px(px(14.))
        .py(px(8.))
        .min_w(px(130.))
        .border_1()
        .border_color(t::c(0.1))
        .bg(t::c(0.025))
        .child(cap(label.to_owned(), 9.0, t::dim()))
        .child(big(value, 20.0, c))
        .child(num(sub, 9.5, t::faint()))
}

/// The gates as a row of cells: passed ones filled, the one reached in its outcome's colour.
pub(crate) fn pipeline(program: &Value) -> gpui::Div {
    let passed: Vec<String> = program["passed"].as_array().into_iter().flatten().map(s).collect();
    let last = s(&program["last"]["gate"]);
    let outcome = s(&program["last"]["outcome"]);
    div().flex().gap(px(2.)).children(GATES.iter().map(|g| {
        let done = passed.iter().any(|p| p == g);
        let here = *g == last && !done;
        let c = if done {
            t::up_c()
        } else if here {
            match outcome.as_str() {
                "failed" => t::down_c(),
                _ => t::info(),
            }
        } else {
            t::c(0.18)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .w(px(58.))
            .child(div().h(px(5.)).w_full().bg(if done || here { c } else { t::c(0.1) }))
            .child(cap(g.to_string(), 7.5, if done || here { c } else { t::faint() }))
    }))
}

/// A row of the agents' log: when, who, what kind, the symbol (a click opens it in
/// Research), the title and, when picked, the whole why.
fn log_row(i: usize, r: &Value, open: bool, cx: &mut Context<Page>) -> AnyElement {
    let kind = s(&r["kind"]);
    let title = s(&r["title"]);
    let c = match kind.as_str() {
        "call" if title.starts_with("lesson") => t::acc_hi(),
        "call" => t::info(),
        "memory" => t::agent(),
        "signalled" | "alarm" => t::alert(),
        _ => t::dim(),
    };
    let sym = r["symbol"].as_str().map(str::to_owned);
    let text = s(&r["text"]);
    let at = r["at"].as_i64().unwrap_or(0);
    div()
        .id(("log-row", i))
        .flex()
        .flex_col()
        .py(px(4.))
        .px(px(4.))
        .border_b_1()
        .border_color(t::c(0.05))
        .cursor_pointer()
        .hover(|d| d.bg(t::c(0.04)))
        .on_click(cx.listener(move |p, _, _, cx| {
            p.picked = if p.picked == Some(i) { None } else { Some(i) };
            cx.notify();
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().w(px(84.)).child(num(
                    format!("{} {}", t::day(at), t::hm(at)),
                    9.5,
                    t::faint(),
                )))
                .child(div().w(px(120.)).overflow_hidden().child(num(
                    s(&r["agent"]),
                    10.5,
                    t::agent(),
                )))
                .child(div().w(px(58.)).child(cap(kind.replace('_', " "), 8.5, c)))
                .children(sym.map(|sym| {
                    let s2 = sym.clone();
                    div()
                        .id(("log-sym", i))
                        .w(px(52.))
                        .cursor_pointer()
                        .hover(|d| d.underline())
                        .child(num(sym, 10.5, t::acc_hi()))
                        .on_click(cx.listener(move |p, _, w, cx| {
                            cx.stop_propagation();
                            p.hub.update(cx, |h, cx| h.set_symbol(&s2, cx));
                            crate::shell::run_with(cx, "research", w);
                        }))
                }))
                .child(div().flex_1().overflow_hidden().child(num(title, 10.5, t::text()))),
        )
        .when(!text.is_empty(), |d| {
            d.child(div().pl(px(92.)).child(t::body(
                if open || text.chars().count() <= 150 {
                    text.clone()
                } else {
                    format!("{}…", text.chars().take(150).collect::<String>())
                },
                10.5,
                t::text_a(if open { 0.85 } else { 0.55 }),
            )))
        })
        .into_any_element()
}

/// The command that starts an agent, with a button that copies it.
fn start_line(id: (&'static str, usize), command: String) -> gpui::Div {
    let copy = command.clone();
    div().flex().items_center().gap(px(6.)).child(num(format!("$ {command}"), 9.5, t::dim())).child(
        btn(id, "copy").small().ghost().on_click(move |_, _, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
            crate::shell::toast(cx, "Copied", &copy, nt_kit::overlay::ToastKind::Info);
        }),
    )
}

/// An agent's card: its state, what it does, what it has done and when it last acted; a
/// click opens its window.
fn agent_card(i: usize, a: &AgentInfo) -> gpui::Stateful<gpui::Div> {
    let on = a.active();
    let name = a.name.clone();
    let c = if on { state_colour(&a.state) } else { t::faint() };
    div()
        .id(("agent-card", i))
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(10.))
        .border_1()
        .border_color(if on { t::alpha(c, 0.6) } else { t::c(0.1) })
        .bg(if on { t::alpha(c, 0.05) } else { t::c(0.02) })
        .cursor_pointer()
        .hover(|d| d.bg(t::c(0.06)))
        .on_click(move |_, w, cx| crate::shell::open_agent_tab(cx, &name, w))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(dot(c, on))
                .child(big(a.name.to_uppercase(), 13.0, t::text()))
                .child(cap(a.kind.to_uppercase(), 8.5, t::dim()))
                .child(div().flex_1())
                .child(cap(
                    if on {
                        format!("{} · {}", a.state.replace('_', " "), a.running)
                    } else {
                        "idle".into()
                    },
                    8.5,
                    c,
                )),
        )
        .child(t::body(a.description.clone(), 10.5, t::text_a(0.7)))
        .child(
            div()
                .flex()
                .gap(px(10.))
                .child(num(format!("runs {}", a.runs), 10.0, t::text_a(0.8)))
                .child(num(format!("calls {}", a.calls), 10.0, t::text_a(0.8)))
                .child(num(format!("{} tok", thousands(a.tokens)), 10.0, t::text_a(0.8)))
                .when(a.usd > 0.0, |d| d.child(num(format!("${:.2}", a.usd), 10.0, t::text_a(0.8))))
                .child(div().flex_1())
                .children(a.functions.iter().map(|f| cap(f.clone(), 8.0, t::info()))),
        )
        .child(match a.last_ms {
            Some(ms) => num(format!("last: {} · {}", a.last, ago_ms(ms)), 9.5, t::dim()),
            None => num("has not run yet", 9.5, t::faint()),
        })
}

pub fn section(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let tab = p.tab.min(TABS.len() - 1);
    let body = match tab {
        0 => overview(p, cx),
        1 => processes(p, cx),
        2 => log(p, cx),
        3 => programs(p, cx),
        4 => theses(p, cx),
        _ => tools(p, cx),
    };
    let h = p.h(cx);
    let running = h.agents.iter().filter(|a| a.active()).count();
    let auto_on = h.views.get("autonomy").is_some_and(|v| v["switch"]["on"] == true);
    let head = div()
        .px(px(16.))
        .pt(px(12.))
        .flex()
        .items_end()
        .gap(px(14.))
        .child(big("AGENTS", 18.0, t::text()))
        .child(cap(TABS[tab].to_uppercase(), 10.0, t::dim()))
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(dot(if running > 0 { t::up_c() } else { t::faint() }, running > 0))
                .child(num(format!("{running} running of {}", h.agents.len()), 10.5, t::dim())),
        )
        .child(cap(
            if auto_on { "AUTONOMOUS PAPER: ON" } else { "AUTONOMOUS PAPER: OFF" },
            9.5,
            if auto_on { t::up_c() } else { t::faint() },
        ));
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(head)
        .child(page_tabs(p, &TABS, cx))
        .child(body)
        .into_any_element()
}

fn overview(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    let agents = h.agents.clone();
    let log: Vec<Value> = h.agent_log.iter().take(40).cloned().collect();
    let programs: Vec<Value> =
        h.views.get("programs").and_then(|v| v["programs"].as_array().cloned()).unwrap_or_default();
    let in_mode =
        h.views.get("autonomy").and_then(|v| v["programs"].as_array().map(Vec::len)).unwrap_or(0);
    let theses: Vec<Value> =
        h.views.get("theses").and_then(|v| v["theses"].as_array().cloned()).unwrap_or_default();
    let procs = h
        .runtime
        .as_ref()
        .and_then(|r| r["host"]["processes"].as_array().map(Vec::len))
        .unwrap_or(0);
    let count = |st: &str| theses.iter().filter(|x| x["status"] == st).count();
    let (pending, confirmed, invalidated) =
        (count("pending"), count("confirmed"), count("invalidated"));
    let judged = confirmed + invalidated;
    let hit = if judged > 0 { confirmed as f64 / judged as f64 } else { 0.0 };
    let calls: u64 = agents.iter().map(|a| a.calls).sum();
    let tokens: u64 = agents.iter().map(|a| a.tokens).sum();
    let running = agents.iter().filter(|a| a.active()).count();
    let strip = div()
        .flex()
        .gap(px(8.))
        .flex_wrap()
        .child(kpi(
            "AGENTS",
            format!("{running} / {}", agents.len()),
            format!("{procs} processes on the host"),
            if running > 0 { t::up_c() } else { t::text() },
        ))
        .child(kpi(
            "MODEL CALLS",
            thousands(calls),
            format!("{} tokens", thousands(tokens)),
            t::text(),
        ))
        .child(kpi(
            "PROGRAMS",
            programs.len().to_string(),
            format!("{in_mode} in the paper mode"),
            t::acc_hi(),
        ))
        .child(kpi(
            "THESES",
            theses.len().to_string(),
            format!("{pending} pending · {confirmed} right · {invalidated} wrong"),
            t::text(),
        ))
        .child(kpi(
            "HIT RATE",
            if judged > 0 { format!("{:.0}%", hit * 100.0) } else { "—".into() },
            format!("of {judged} audited"),
            if judged == 0 { t::dim() } else { t::updown(hit - 0.5) },
        ));
    let cards = div().flex().flex_wrap().gap(px(8.)).children(
        agents.iter().enumerate().map(|(i, a)| div().w(relative(0.49)).child(agent_card(i, a))),
    );
    let pipeline_el = panel(
        "PROGRAMS THROUGH THE GATES",
        Some(
            btn("ov-programs", "all programs")
                .small()
                .ghost()
                .on_click(cx.listener(|p, _, _, cx| {
                    p.tab = 3;
                    cx.notify();
                }))
                .into_any_element(),
        ),
    )
    .children(programs.iter().take(8).enumerate().map(|(i, r)| {
        let name = s(&r["name"]);
        div()
            .id(("ov-prog", i))
            .flex()
            .items_center()
            .gap(px(10.))
            .py(px(3.))
            .cursor_pointer()
            .hover(|d| d.bg(t::c(0.05)))
            .on_click(move |_, w, cx| crate::shell::open_program(cx, &name, w))
            .child(div().w(px(220.)).overflow_hidden().child(num(
                format!("{}@{}", s(&r["name"]), r["version"]),
                11.0,
                t::text(),
            )))
            .child(pipeline(r))
    }))
    .when(programs.is_empty(), |d| {
        d.child(t::body("No program yet: a writer turns a thesis into one.", 11.0, t::faint()))
    });
    let picked = p.picked;
    let log_el = panel("LIVE LOG", None)
        .children(log.iter().enumerate().map(|(i, r)| log_row(i, r, picked == Some(i), cx)))
        .when(log.is_empty(), |d| d.child(t::body("The journal is empty.", 11.0, t::faint())));
    scroll(
        "agents-overview",
        div().flex().flex_col().gap(px(12.)).child(strip).child(
            div()
                .flex()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(cards)
                        .child(pipeline_el),
                )
                .child(div().w(relative(0.42)).flex_shrink_0().child(log_el)),
        ),
    )
}

fn signal_btn(pid: u64, sig: &'static str, cx: &mut Context<Page>) -> AnyElement {
    let b = btn(gpui::ElementId::Name(format!("sig-{pid}-{sig}").into()), sig).small();
    let b = if matches!(sig, "kill" | "term") { b.danger() } else { b.ghost() };
    b.on_click(cx.listener(move |_, _, _, cx| {
        let rx = crate::feed::agents_cli(vec![
            "kill".into(),
            pid.to_string(),
            "--signal".into(),
            sig.into(),
        ]);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
                if let Ok(r) = rx.try_recv() {
                    let shown = this.update(cx, |_, cx| match r {
                        Ok(_) => crate::shell::toast(
                            cx,
                            &format!("{sig} sent to {pid}"),
                            "the host applies it within a second",
                            nt_kit::overlay::ToastKind::Info,
                        ),
                        Err(e) => crate::shell::toast(
                            cx,
                            "The signal did not go",
                            &e,
                            nt_kit::overlay::ToastKind::Warn,
                        ),
                    });
                    if shown.is_err() {
                        // The page closed; nothing to show.
                    }
                    break;
                }
            }
        })
        .detach();
    }))
    .into_any_element()
}

/// The runtime's host as a process table, refreshed every few seconds, with signals; the
/// journal's runs under it.
fn processes(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    let rt = h.runtime.clone().unwrap_or(Value::Null);
    let agents = h.agents.clone();
    let host = &rt["host"];
    let procs = host["processes"].as_array().cloned().unwrap_or_default();
    let most_tokens = procs.iter().filter_map(|p| p["tokens"].as_u64()).max().unwrap_or(1).max(1);
    let head_cell = |text: &str, w: f32| {
        let d = div().overflow_hidden();
        let d = if w > 0.0 { d.w(px(w)).flex_shrink_0() } else { d.flex_1() };
        d.child(cap(text.to_owned(), 9.0, t::dim()))
    };
    let table = if host.is_null() {
        panel("NO HOST RUNNING", None)
            .child(t::body(
                "The agents run as processes of `norsty run`; start one at a terminal and it shows here with its quotas, state and spend. The commands:",
                11.0,
                t::text_a(0.7),
            ))
            .children(agents.iter().enumerate().filter(|(_, a)| !a.start.is_empty()).map(|(i, a)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(90.)).child(num(a.name.clone(), 10.5, t::agent())))
                    .child(start_line(("start-cmd", i), a.start.clone()))
            }))
    } else {
        panel(
            format!("HOST · {} PROCESSES", procs.len()),
            Some(
                num(
                    format!("table of {}", ago_ms(host["at"].as_i64().unwrap_or(0))),
                    9.5,
                    t::faint(),
                )
                .into_any_element(),
            ),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .py(px(3.))
                .border_b_1()
                .border_color(t::c(0.1))
                .child(head_cell("pid", 44.0))
                .child(head_cell("ppid", 44.0))
                .child(head_cell("name", 200.0))
                .child(head_cell("group", 80.0))
                .child(head_cell("prio", 80.0))
                .child(head_cell("state", 120.0))
                .child(head_cell("calls", 50.0))
                .child(head_cell("tokens", 150.0))
                .child(head_cell("usd", 60.0))
                .child(head_cell("signal", 0.0)),
        )
        .children(procs.iter().map(|pr| {
            let pid = pr["pid"].as_u64().unwrap_or(0);
            let state = pr["state"].as_str().map_or_else(|| pr["state"].to_string(), str::to_owned);
            let tokens = pr["tokens"].as_u64().unwrap_or(0);
            let c = state_colour(&state);
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .py(px(3.))
                .border_b_1()
                .border_color(t::c(0.05))
                .child(div().w(px(44.)).child(num(pid.to_string(), 10.5, t::text())))
                .child(div().w(px(44.)).child(num(
                    pr["parent"].as_u64().map_or("-".into(), |x| x.to_string()),
                    10.5,
                    t::faint(),
                )))
                .child(div().w(px(200.)).overflow_hidden().child(num(
                    s(&pr["name"]),
                    10.5,
                    t::agent(),
                )))
                .child(div().w(px(80.)).child(num(s(&pr["group"]), 10.0, t::dim())))
                .child(div().w(px(80.)).child(num(s(&pr["priority"]), 10.0, t::dim())))
                .child(
                    div()
                        .w(px(120.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(dot(c, true))
                        .child(num(state.replace('_', " "), 10.0, c)),
                )
                .child(div().w(px(50.)).child(num(pr["calls"].to_string(), 10.5, t::text())))
                .child(
                    div()
                        .w(px(150.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div().w(px(80.)).h(px(6.)).bg(t::c(0.08)).child(
                                div()
                                    .h_full()
                                    .w(relative(tokens as f32 / most_tokens as f32))
                                    .bg(t::info()),
                            ),
                        )
                        .child(num(thousands(tokens), 10.0, t::text_a(0.8))),
                )
                .child(div().w(px(60.)).child(num(
                    format!("{:.4}", pr["usd"].as_f64().unwrap_or(0.0)),
                    10.0,
                    t::dim(),
                )))
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .child(signal_btn(pid, "stop", cx))
                        .child(signal_btn(pid, "cont", cx))
                        .child(signal_btn(pid, "term", cx))
                        .child(signal_btn(pid, "kill", cx)),
                )
        }))
    };
    let runs = rt["runs"].as_array().cloned().unwrap_or_default();
    let most_calls = runs.iter().filter_map(|r| r["calls"].as_u64()).max().unwrap_or(1).max(1);
    let runs_el =
        panel(format!("THE JOURNAL · {} RUNS", runs.len()), None).children(runs.iter().map(|r| {
            let started = r["started_ms"].as_i64().unwrap_or(0);
            let ended = r["ended_ms"].as_i64();
            let calls = r["calls"].as_u64().unwrap_or(0);
            let syms = r["what"]["symbols"]
                .as_array()
                .map(|a| a.iter().map(s).collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            let lasted = ended.map_or("running".into(), |e| {
                let m = (e - started) / 60_000;
                if m >= 1440 {
                    format!("{} d", m / 1440)
                } else if m >= 60 {
                    format!("{} h", m / 60)
                } else {
                    format!("{} s", (e - started) / 1000)
                }
            });
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .py(px(3.))
                .border_b_1()
                .border_color(t::c(0.05))
                .child(div().w(px(150.)).child(num(s(&r["run"]), 10.0, t::faint())))
                .child(div().w(px(70.)).child(cap(
                    s(&r["what"]["what"]).to_uppercase(),
                    9.0,
                    t::acc_hi(),
                )))
                .child(div().w(px(240.)).overflow_hidden().child(num(syms, 10.0, t::text_a(0.8))))
                .child(div().w(px(110.)).child(num(
                    format!("{} {}", t::day(started / 1000), t::hm(started / 1000)),
                    10.0,
                    t::dim(),
                )))
                .child(div().w(px(80.)).child(num(
                    lasted,
                    10.0,
                    if ended.is_none() { t::up_c() } else { t::dim() },
                )))
                .child(div().w(px(80.)).child(num(format!("{} ev", r["events"]), 10.0, t::dim())))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div().w(px(120.)).h(px(6.)).bg(t::c(0.08)).child(
                                div()
                                    .h_full()
                                    .w(relative(calls as f32 / most_calls as f32))
                                    .bg(t::agent()),
                            ),
                        )
                        .child(num(format!("{calls} calls"), 10.0, t::text_a(0.8))),
                )
        }));
    let memory: Vec<(String, u64)> = rt["memory"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.clone(), v.as_u64().unwrap_or(0)))
        .collect();
    let memory_el = panel("MEMORY BY SCOPE", None)
        .when(memory.is_empty(), |d| d.child(t::body("No facts known now.", 11.0, t::faint())))
        .children(memory.into_iter().map(|(k, n)| {
            div()
                .flex()
                .gap(px(10.))
                .child(div().w(px(200.)).child(num(k, 10.5, t::text())))
                .child(num(n.to_string(), 10.5, t::dim()))
        }));
    scroll(
        "agents-processes",
        div().flex().flex_col().gap(px(12.)).child(table).child(runs_el).child(memory_el),
    )
}

/// The log of every agent, filtered by kind, agent and the open symbol.
fn log(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    if p.got("log").is_none() && !p.busy("log") && p.failed("log").is_none() {
        p.fetch("log", vec!["log".into(), "--limit".into(), "800".into()], cx);
    }
    let rows: Vec<Value> =
        p.got("log").and_then(|v| v["rows"].as_array().cloned()).unwrap_or_default();
    let kind = p.num("log_kind", 0.0) as usize;
    let agent = p.strs.get("log_agent").cloned().unwrap_or_default();
    let only_sym = p.flag("log_sym");
    let sym = p.h(cx).symbol.clone();
    let mut agents: Vec<String> = rows.iter().map(|r| s(&r["agent"])).collect();
    agents.sort();
    agents.dedup();
    let shown: Vec<&Value> = rows
        .iter()
        .filter(|r| {
            let k = s(&r["kind"]);
            let title = s(&r["title"]);
            let by_kind = match kind {
                1 => k == "call" && title.starts_with("read"),
                2 => k == "call" && title.starts_with("lesson"),
                3 => k == "call" && title.starts_with("wrote"),
                4 => k == "memory",
                5 => matches!(k.as_str(), "spawned" | "signalled" | "alarm" | "tool"),
                _ => true,
            };
            by_kind
                && (agent.is_empty() || s(&r["agent"]) == agent)
                && (!only_sym || r["symbol"].as_str() == Some(sym.as_str()))
        })
        .take(400)
        .collect();
    let filters = div()
        .flex()
        .items_center()
        .flex_wrap()
        .gap(px(8.))
        .child(segmented(
            "log-kind",
            &LOG_KINDS,
            kind,
            cx.listener(|p, i: &usize, _, cx| {
                p.nums.insert("log_kind", *i as f64);
                p.picked = None;
                cx.notify();
            }),
        ))
        .child(chip("log-sym", format!("only {sym}"), only_sym, None).on_click(cx.listener(
            |p, _, _, cx| {
                let v = !p.flag("log_sym");
                p.flags.insert("log_sym", v);
                cx.notify();
            },
        )))
        .child(chip("log-all", "every agent", agent.is_empty(), None).on_click(cx.listener(
            |p, _, _, cx| {
                p.strs.remove("log_agent");
                cx.notify();
            },
        )))
        .children(agents.into_iter().enumerate().take(12).map(|(i, a)| {
            let on = a == agent;
            let a2 = a.clone();
            chip(("log-agent", i), a, on, Some(t::agent())).on_click(cx.listener(
                move |p, _, _, cx| {
                    p.strs.insert("log_agent", a2.clone());
                    cx.notify();
                },
            ))
        }))
        .child(div().flex_1())
        .child(num(format!("{} of {}", shown.len(), rows.len()), 10.0, t::faint()))
        .child(btn("log-refresh", "refresh").small().ghost().on_click(cx.listener(
            |p, _, _, cx| {
                p.data.remove("log");
                cx.notify();
            },
        )));
    let picked = p.picked;
    let list = div()
        .flex()
        .flex_col()
        .when(p.busy("log") && rows.is_empty(), |d| {
            d.child(num("reading the journal…", 11.0, t::faint()))
        })
        .when(!p.busy("log") && shown.is_empty(), |d| {
            d.child(t::body("Nothing matches.", 11.0, t::faint()))
        })
        .children(shown.into_iter().enumerate().map(|(i, r)| log_row(i, r, picked == Some(i), cx)));
    div()
        .flex_1()
        .min_h(px(0.))
        .flex()
        .flex_col()
        .child(div().px(px(12.)).pt(px(10.)).child(filters))
        .child(scroll("agents-log", list))
        .into_any_element()
}

/// The agents' programs: who wrote each from which thesis, the gates it passed, whether it
/// trades in the paper mode; a click reads its code.
fn programs(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    let all: Vec<Value> =
        h.views.get("programs").and_then(|v| v["programs"].as_array().cloned()).unwrap_or_default();
    let in_mode: Vec<String> = h
        .views
        .get("autonomy")
        .and_then(|v| v["programs"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(s)
        .collect();
    if all.is_empty() {
        return scroll(
            "agents-programs",
            nt_kit::empty(
                "No program yet",
                "norsty run write --name N --thesis T: a writer turns a thesis into one",
            ),
        );
    }
    scroll(
        "agents-programs",
        div().flex().flex_col().gap(px(8.)).children(all.iter().enumerate().map(|(i, r)| {
            let name = s(&r["name"]);
            let id = format!("{}@{}", name, r["version"]);
            let trading = in_mode.contains(&id);
            let created = r["created_ms"].as_i64().unwrap_or(0);
            let n2 = name;
            div()
                .id(("program-card", i))
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(10.))
                .border_1()
                .border_color(if trading { t::alpha(t::up_c(), 0.5) } else { t::c(0.1) })
                .bg(t::c(0.02))
                .cursor_pointer()
                .hover(|d| d.bg(t::c(0.05)))
                .on_click(move |_, w, cx| crate::shell::open_program(cx, &n2, w))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(big(id, 14.0, t::text()))
                        .when(trading, |d| d.child(cap("IN THE PAPER MODE", 9.0, t::up_c())))
                        .child(div().flex_1())
                        .child(num(
                            format!("by {} · {}", s(&r["author"]), t::date(created / 1000)),
                            10.0,
                            t::agent(),
                        ))
                        .child(btn(("read-code", i), "read the code").small()),
                )
                .child(pipeline(r))
                .child(t::body(s(&r["thesis"]), 11.0, t::text_a(0.75)))
        })),
    )
}

/// The theses with their audits, and the lessons the auditor drew from them.
fn theses(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    let all: Vec<Value> =
        h.views.get("theses").and_then(|v| v["theses"].as_array().cloned()).unwrap_or_default();
    let lessons: Vec<Value> =
        h.agent_log.iter().filter(|r| s(&r["title"]).starts_with("lesson")).cloned().collect();
    let status = p.num("th_status", 0.0) as usize;
    let want = ["", "pending", "confirmed", "invalidated"][status.min(3)];
    let count = |st: &str| all.iter().filter(|x| x["status"] == st).count();
    let (n_p, n_c, n_i) = (count("pending"), count("confirmed"), count("invalidated"));
    let total = (n_p + n_c + n_i).max(1) as f32;
    let bar = div()
        .flex()
        .h(px(8.))
        .w_full()
        .child(div().h_full().w(relative(n_c as f32 / total)).bg(t::up_c()))
        .child(div().h_full().w(relative(n_i as f32 / total)).bg(t::down_c()))
        .child(div().h_full().w(relative(n_p as f32 / total)).bg(t::c(0.2)));
    let filter = segmented(
        "th-status",
        &["All", "Pending", "Right", "Wrong"],
        status,
        cx.listener(|p, i: &usize, _, cx| {
            p.nums.insert("th_status", *i as f64);
            cx.notify();
        }),
    );
    let list = div().flex().flex_col().gap(px(6.)).children(
        all.iter().filter(|th| want.is_empty() || th["status"] == want).take(200).enumerate().map(
            |(i, th)| {
                let st = s(&th["status"]);
                let c = match st.as_str() {
                    "confirmed" => t::up_c(),
                    "invalidated" => t::down_c(),
                    _ => t::dim(),
                };
                let sym = s(&th["symbol"]);
                let s2 = sym.clone();
                let made = th["made_ms"].as_i64().unwrap_or(0);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .p(px(8.))
                    .border_l_2()
                    .border_color(c)
                    .bg(t::c(0.02))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(num(format!("#{}", th["id"]), 10.0, t::faint()))
                            .child(
                                div()
                                    .id(("th-sym", i))
                                    .cursor_pointer()
                                    .hover(|d| d.underline())
                                    .child(big(sym, 13.0, t::acc_hi()))
                                    .on_click(cx.listener(move |p, _, w, cx| {
                                        p.hub.update(cx, |h, cx| h.set_symbol(&s2, cx));
                                        crate::shell::run_with(cx, "research", w);
                                    })),
                            )
                            .child(cap(
                                s(&th["direction"]).to_uppercase(),
                                9.5,
                                if th["direction"] == "up" { t::up_c() } else { t::down_c() },
                            ))
                            .child(num(
                                format!(
                                    "@ {:.2} · {}",
                                    th["made_close"].as_f64().unwrap_or(0.0),
                                    t::date(made / 1000)
                                ),
                                10.0,
                                t::dim(),
                            ))
                            .child(div().flex_1())
                            .child(cap(
                                format!(
                                    "{st}{}",
                                    th["moved_boxes"]
                                        .as_f64()
                                        .map(|b| format!(" · {b:+.1} boxes"))
                                        .unwrap_or_default()
                                ),
                                9.0,
                                c,
                            ))
                            .when(th["held_out"] == true, |d| {
                                d.child(cap("HELD OUT", 8.5, t::alert()))
                            }),
                    )
                    .child(t::body(s(&th["claim"]), 10.5, t::text_a(0.8)))
                    .children(
                        th["lesson"]
                            .as_str()
                            .map(|l| t::body(format!("lesson: {l}"), 10.5, t::acc_hi())),
                    )
            },
        ),
    );
    let picked = p.picked;
    let lessons_el = panel(format!("LESSONS · {}", lessons.len()), None).children(
        lessons.iter().take(40).enumerate().map(|(i, r)| log_row(i, r, picked == Some(i), cx)),
    );
    scroll(
        "agents-theses",
        div()
            .flex()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().flex().items_center().gap(px(12.)).child(filter).child(num(
                        format!("{n_c} right · {n_i} wrong · {n_p} pending"),
                        10.5,
                        t::dim(),
                    )))
                    .child(bar)
                    .child(list),
            )
            .child(div().w(relative(0.36)).flex_shrink_0().child(lessons_el)),
    )
}

fn tools(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let i = p.sub.min(TOOLS.len() - 1);
    let sym = p.h(cx).symbol.clone();
    let body = super::research::tool(p, TOOL_ASKS[i], cx);
    div()
        .flex_1()
        .min_h(px(0.))
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(12.))
                .pt(px(10.))
                .flex()
                .items_center()
                .gap(px(12.))
                .child(segmented(
                    "tools",
                    &TOOLS,
                    i,
                    cx.listener(|p, i: &usize, _, cx| {
                        p.sub = *i;
                        cx.notify();
                    }),
                ))
                .child(div().flex_1())
                .child(num(format!("on {sym}"), 11.0, t::acc_hi())),
        )
        .child(if matches!(TOOL_ASKS[i], "sim" | "scenarios" | "search" | "ladder") {
            // The charts take the whole height; their own lists scroll inside.
            div().flex_1().min_h(px(0.)).p(px(12.)).flex().flex_col().child(body).into_any_element()
        } else {
            scroll("agents-tools", body)
        })
        .into_any_element()
}

/// An agent's window: what it is and does, how to start it, what it has done, what it made
/// (the writer's programs, the researcher's theses, the auditor's lessons), its processes
/// on the host and its log.
pub fn agent_window(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let name = match &p.arg {
        Some(Arg::Symbol(n)) => n.clone(),
        Some(Arg::Tab(_)) | None => String::new(),
    };
    let h = p.h(cx);
    let Some(a) = h.agents.iter().find(|a| a.name == name).cloned() else {
        return scroll(
            "agent",
            nt_kit::empty(name.to_uppercase(), "the runtime does not list this agent"),
        );
    };
    let procs: Vec<Value> = h
        .runtime
        .as_ref()
        .and_then(|r| r["host"]["processes"].as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|pr| belongs(&name, pr["name"].as_str().unwrap_or("")))
        .collect();
    let log: Vec<Value> = h
        .agent_log
        .iter()
        .filter(|r| belongs(&name, r["agent"].as_str().unwrap_or("")))
        .take(60)
        .cloned()
        .collect();
    let programs: Vec<Value> = h
        .views
        .get("programs")
        .and_then(|v| v["programs"].as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|r| name == "writer" && s(&r["author"]).starts_with("writer"))
        .collect();
    let theses: Vec<Value> = h
        .views
        .get("theses")
        .and_then(|v| v["theses"].as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|th| {
            (name == "researcher" && s(&th["author"]).starts_with("researcher"))
                || (name == "auditor" && th["status"] != "pending")
        })
        .take(30)
        .collect();
    let on = a.active();
    let c = if on { state_colour(&a.state) } else { t::faint() };
    let head = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(dot(c, on))
                .child(big(a.name.to_uppercase(), 18.0, t::text()))
                .child(cap(a.kind.to_uppercase(), 9.5, t::dim()))
                .child(div().flex_1())
                .child(cap(if on { a.state.replace('_', " ") } else { "idle".into() }, 10.0, c)),
        )
        .child(t::body(a.description.clone(), 12.0, t::text_a(0.8)))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(kpi("RUNS", a.runs.to_string(), "it took part in".into(), t::text()))
                .child(kpi("CALLS", a.calls.to_string(), "to the model".into(), t::text()))
                .child(kpi("TOKENS", thousands(a.tokens), format!("${:.2}", a.usd), t::text()))
                .child(kpi(
                    "LAST",
                    a.last_ms.map_or("—".into(), ago_ms),
                    a.last.chars().take(28).collect(),
                    t::text(),
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(cap("FUNCTIONS", 9.0, t::dim()))
                .children(a.functions.iter().map(|f| num(f.clone(), 10.5, t::info())))
                .when(a.functions.is_empty(), |d| {
                    d.child(num("none: it calls no model", 10.5, t::faint()))
                }),
        )
        .when(!a.start.is_empty(), |d| d.child(start_line(("agent-start", 0), a.start.clone())));
    let procs_el = (!procs.is_empty()).then(|| {
        panel(format!("ON THE HOST · {}", procs.len()), None).children(procs.iter().map(|pr| {
            let pid = pr["pid"].as_u64().unwrap_or(0);
            let state = pr["state"].as_str().map_or_else(|| pr["state"].to_string(), str::to_owned);
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(num(pid.to_string(), 10.5, t::text()))
                .child(num(s(&pr["name"]), 10.5, t::agent()))
                .child(num(state.replace('_', " "), 10.0, state_colour(&state)))
                .child(div().flex_1())
                .child(signal_btn(pid, "stop", cx))
                .child(signal_btn(pid, "cont", cx))
                .child(signal_btn(pid, "kill", cx))
        }))
    });
    let made_el = (!programs.is_empty()).then(|| {
        panel(format!("PROGRAMS IT WROTE · {}", programs.len()), None).children(
            programs.iter().enumerate().map(|(i, r)| {
                let n2 = s(&r["name"]);
                div()
                    .id(("agent-prog", i))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .py(px(3.))
                    .cursor_pointer()
                    .hover(|d| d.bg(t::c(0.05)))
                    .on_click(move |_, w, cx| crate::shell::open_program(cx, &n2, w))
                    .child(div().w(px(220.)).overflow_hidden().child(num(
                        format!("{}@{}", s(&r["name"]), r["version"]),
                        11.0,
                        t::text(),
                    )))
                    .child(pipeline(r))
            }),
        )
    });
    let theses_el = (!theses.is_empty()).then(|| {
        panel(if name == "auditor" { "THESES IT AUDITED" } else { "THESES IT STATED" }, None)
            .children(theses.iter().map(|th| {
                let st = s(&th["status"]);
                div()
                    .flex()
                    .gap(px(10.))
                    .child(num(s(&th["symbol"]), 11.0, t::acc_hi()))
                    .child(num(s(&th["direction"]), 10.5, t::text()))
                    .child(num(
                        st.clone(),
                        10.0,
                        match st.as_str() {
                            "confirmed" => t::up_c(),
                            "invalidated" => t::down_c(),
                            _ => t::dim(),
                        },
                    ))
                    .child(div().flex_1().overflow_hidden().child(t::body(
                        s(&th["claim"]).chars().take(120).collect::<String>(),
                        10.0,
                        t::text_a(0.6),
                    )))
            }))
    });
    let picked = p.picked;
    let log_el = panel(format!("ITS LOG · {}", log.len()), None)
        .when(log.is_empty(), |d| d.child(t::body("Nothing in the journal yet.", 11.0, t::faint())))
        .children(log.iter().enumerate().map(|(i, r)| log_row(i, r, picked == Some(i), cx)));
    scroll(
        "agent",
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(head)
            .children(procs_el)
            .children(made_el)
            .children(theses_el)
            .child(log_el),
    )
}
