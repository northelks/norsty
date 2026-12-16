//! The Agents section in five tabs (plan A6b, 2026-12-16). Overview: every agent with what it
//! has done, the programs on their way through the gates, the theses' score and the live
//! log. Programs: the agents' programs with their gates (a click reads the code), the gate
//! tools (simulation, scenarios, shadow) and the trial ledger. Theses: what the researchers
//! said and what the auditor learned, and the agents' memory. Runtime: the host as a process
//! table (htop) with signals and the journal's runs, the log, the evals. Studies: search,
//! atlas and ladder. And the agent's own window.

use gpui::{AnyElement, Context, Hsla, Window, div, prelude::*, px, relative};
use nt_data::proto::agents::{Log, LogRow, Process};
use nt_data::proto::programs::{
    Direction, Gate, GateFunnel, GateRow, Outcome, ProgramRow, ProgramView, Thesis, ThesisStatus,
};
use nt_kit::theme::{self as t, big, cap, num};
use nt_kit::{btn, chip, segmented};
use serde_json::Value;

use super::Arg;
use super::page::{Page, page_tabs, scroll};
use crate::hub::AgentInfo;

const TABS: [&str; 5] = ["Overview", "Programs", "Theses", "Runtime", "Studies"];

/// The tab and the view inside it named `tab` or `tab/view` (any case), for
/// `--page agents:<tab>[/<view>]`.
pub fn tab_of(name: &str) -> Option<(usize, usize)> {
    let (tab_name, view_name) = name.split_once('/').map_or((name, None), |(t, v)| (t, Some(v)));
    let tab = TABS.iter().position(|tab| tab.eq_ignore_ascii_case(tab_name))?;
    let views: &[(&str, View)] = match tab {
        1 => &PROGRAMS_VIEWS,
        2 => &THESES_VIEWS,
        3 => &RUNTIME_VIEWS,
        4 => &STUDIES_VIEWS,
        _ => &[],
    };
    let sub = view_name
        .and_then(|v| views.iter().position(|(name, _)| name.eq_ignore_ascii_case(v)))
        .unwrap_or(0);
    Some((tab, sub))
}

/// A view inside a tab: one of the section's own, or a research tool by its ask.
#[derive(Clone, Copy)]
enum View {
    Own(fn(&mut Page, &mut Context<Page>) -> AnyElement),
    Tool(&'static str),
}

const PROGRAMS_VIEWS: [(&str, View); 5] = [
    ("Programs", View::Own(programs)),
    ("Simulation", View::Tool("sim")),
    ("Scenarios", View::Tool("scenarios")),
    ("Shadow", View::Tool("shadow")),
    ("Ledger", View::Tool("ledger")),
];
const THESES_VIEWS: [(&str, View); 2] =
    [("Theses", View::Own(theses)), ("Memory", View::Tool("memory"))];
const RUNTIME_VIEWS: [(&str, View); 4] = [
    ("Processes", View::Own(processes)),
    ("Log", View::Own(log)),
    ("Flame", View::Own(super::flame::flame)),
    ("Evals", View::Tool("evals")),
];
const STUDIES_VIEWS: [(&str, View); 6] = [
    ("Shapes", View::Own(super::shapes::shape_map)),
    ("Time", View::Own(super::time_machine::time_machine)),
    ("Breadth", View::Own(super::breadth::breadth)),
    ("Search", View::Tool("search")),
    ("Atlas", View::Tool("atlas")),
    ("Ladder", View::Tool("ladder")),
];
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
pub(crate) fn pipeline(program: &ProgramRow) -> gpui::Div {
    div().flex().gap(px(2.)).children(Gate::ALL.iter().map(|g| {
        let done = program.passed.contains(g);
        let here = program.last.is_some_and(|last| last.gate == *g) && !done;
        let c = if done {
            t::up_c()
        } else if here {
            match program.last.map(|last| last.outcome) {
                Some(Outcome::Failed) => t::down_c(),
                Some(Outcome::Passed | Outcome::Pending) | None => t::info(),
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
            .child(cap(g.name(), 7.5, if done || here { c } else { t::faint() }))
    }))
}

/// A row of the agents' log as shown: a call carries the key of the fact it asserted,
/// folded from the `memory` row after it.
#[derive(Debug, Clone)]
struct Entry {
    row: LogRow,
    remembered: Option<String>,
}

impl From<LogRow> for Entry {
    fn from(row: LogRow) -> Self {
        Self { row, remembered: None }
    }
}

/// A row of the agents' log: when, who, what kind, the symbol (a click opens it in
/// Research), the title and, when picked, the whole why.
fn log_row(i: usize, entry: &Entry, open: bool, cx: &mut Context<Page>) -> AnyElement {
    let r = &entry.row;
    let kind = r.kind.clone();
    let title = r.title.clone();
    let c = match kind.as_str() {
        "call" if title.starts_with("lesson") => t::acc_hi(),
        "call" => t::info(),
        "memory" => t::agent(),
        "signalled" | "alarm" => t::alert(),
        _ => t::dim(),
    };
    let sym = r.symbol.clone();
    let remembered = entry.remembered.as_ref().map(|key| format!("→ memory {key}"));
    let text = r.text.clone();
    let at = r.at;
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
                    r.agent.clone(),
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
                .child(div().flex_1().overflow_hidden().child(num(title, 10.5, t::text())))
                .children(remembered.map(|m| num(m, 9.5, t::agent()))),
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
fn agent_card(i: usize, a: &AgentInfo, control: Option<AnyElement>) -> gpui::Stateful<gpui::Div> {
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
                .child(cap(a.group.to_uppercase(), 8.5, t::dim()))
                .child(div().flex_1())
                .child(cap(
                    if on {
                        format!("{} · {}", a.state.replace('_', " "), a.running)
                    } else {
                        "idle".into()
                    },
                    8.5,
                    c,
                ))
                .children(control),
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
        1 => views(p, "programs", &PROGRAMS_VIEWS, cx),
        2 => views(p, "theses", &THESES_VIEWS, cx),
        3 => views(p, "runtime", &RUNTIME_VIEWS, cx),
        _ => views(p, "studies", &STUDIES_VIEWS, cx),
    };
    let h = p.h(cx);
    let running = h.agents.iter().filter(|a| a.active()).count();
    let auto_on = h.views.autonomous();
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
    let log: Vec<Entry> =
        fold_memory(&h.agent_log[..h.agent_log.len().min(60)]).into_iter().take(40).collect();
    let programs = h.views.programs.clone();
    let in_mode = h.views.in_mode().len();
    let theses = &h.views.theses;
    let procs = h.runtime.as_ref().and_then(|r| r.host.as_ref()).map_or(0, |t| t.processes.len());
    let count = |status: ThesisStatus| theses.iter().filter(|x| x.status == status).count();
    let (pending, confirmed, invalidated) = (
        count(ThesisStatus::Pending),
        count(ThesisStatus::Confirmed),
        count(ThesisStatus::Invalidated),
    );
    let theses_count = theses.len();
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
            theses_count.to_string(),
            format!("{pending} pending · {confirmed} right · {invalidated} wrong"),
            t::text(),
        ))
        .child(kpi(
            "HIT RATE",
            if judged > 0 { format!("{:.0}%", hit * 100.0) } else { "—".into() },
            format!("of {judged} audited"),
            if judged == 0 { t::dim() } else { t::updown(hit - 0.5) },
        ));
    let funnel_view = h.views.funnel.clone();
    let symbol = h.symbol.clone();
    let host: Vec<(u64, String)> = h
        .runtime
        .as_ref()
        .and_then(|r| r.host.as_ref())
        .map(|table| table.processes.iter().map(|pr| (pr.pid, pr.name.clone())).collect())
        .unwrap_or_default();
    let cards =
        div().flex().flex_wrap().gap(px(8.)).children(agents.iter().enumerate().map(|(i, a)| {
            let pids =
                host.iter().filter(|(_, n)| belongs(&a.name, n)).map(|(pid, _)| *pid).collect();
            let control = start_stop(i, a, pids, symbol.clone(), cx);
            div().w(relative(0.49)).child(agent_card(i, a, control))
        }));
    let pipeline_el = panel(
        "PROGRAMS THROUGH THE GATES",
        Some(
            btn("ov-programs", "all programs")
                .small()
                .ghost()
                .on_click(cx.listener(|p, _, _, cx| {
                    (p.tab, p.sub) = (1, 0);
                    cx.notify();
                }))
                .into_any_element(),
        ),
    )
    .children(programs.iter().take(8).enumerate().map(|(i, r)| {
        let name = r.name.clone();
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
                format!("{}@{}", r.name, r.version),
                11.0,
                t::text(),
            )))
            .child(pipeline(r))
    }))
    .when(programs.is_empty(), |d| {
        d.child(t::body("No program yet: a writer turns a thesis into one.", 11.0, t::faint()))
    });
    let funnel_el = funnel_view.map(|view| funnel(&view, cx));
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
                        .child(pipeline_el)
                        .children(funnel_el),
                )
                .child(div().w(relative(0.42)).flex_shrink_0().child(log_el)),
        ),
    )
}

fn signal_btn(pid: u64, sig: &'static str, cx: &mut Context<Page>) -> AnyElement {
    let b = btn(gpui::ElementId::Name(format!("sig-{pid}-{sig}").into()), sig).small();
    let b = if matches!(sig, "kill" | "term") { b.danger() } else { b.ghost() };
    b.on_click(cx.listener(move |_, _, _, cx| {
        control(
            "runtime.kill",
            vec![serde_json::json!({ "pid": pid, "signal": sig })],
            format!("{sig} sent to {pid}"),
            cx,
        );
    }))
    .into_any_element()
}

/// Sends a control call of `serve` once per params and toasts how it went: `done` when every
/// call came back, the first error otherwise.
fn control(method: &'static str, calls: Vec<Value>, done: String, cx: &mut Context<Page>) {
    let receivers: Vec<_> = calls
        .into_iter()
        .map(|params| crate::feed::call(crate::hub::Store::Demo, method, params))
        .collect();
    cx.spawn(async move |this, cx| {
        let mut answers = Vec::new();
        while answers.len() < receivers.len() {
            cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
            answers =
                receivers.iter().filter_map(|rx| rx.try_recv().ok()).fold(answers, |mut all, r| {
                    all.push(r);
                    all
                });
        }
        let shown = this.update(cx, |p, cx| {
            match answers.into_iter().find_map(Result::err) {
                None => crate::shell::toast(
                    cx,
                    &done,
                    "the process table shows it within seconds",
                    nt_kit::overlay::ToastKind::Info,
                ),
                Some(e) => crate::shell::toast(
                    cx,
                    "The runtime did not take it",
                    &e,
                    nt_kit::overlay::ToastKind::Warn,
                ),
            }
            p.hub.update(cx, |h, _| h.refresh_agents());
        });
        if shown.is_err() {
            // The page closed; nothing to show.
        }
    })
    .detach();
}

/// Start for an agent the Terminal may start (on the chart's symbol, a strategy's default
/// `pnf_trend`), Stop (term to each of its processes) while it runs.
fn start_stop(
    i: usize,
    a: &AgentInfo,
    pids: Vec<u64>,
    symbol: String,
    cx: &mut Context<Page>,
) -> Option<AnyElement> {
    let name = a.name.clone();
    if a.active() {
        return Some(
            btn(("agent-stop", i), "Stop")
                .small()
                .danger()
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    let calls = pids
                        .iter()
                        .map(|pid| serde_json::json!({ "pid": pid, "signal": "term" }))
                        .collect();
                    control("runtime.kill", calls, format!("{name}: term sent"), cx);
                }))
                .into_any_element(),
        );
    }
    let what = a.spawn?.name();
    let label = if what == "research" { "Start".to_owned() } else { format!("Start on {symbol}") };
    Some(
        btn(("agent-start", i), label)
            .small()
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                let params = serde_json::json!({ "what": what, "symbols": [symbol] });
                control("runtime.spawn", vec![params], format!("{name} started"), cx);
            }))
            .into_any_element(),
    )
}

/// The runtime's host as a process table, refreshed every few seconds, with signals; the
/// journal's runs under it.
fn processes(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    let rt = h.runtime.clone();
    let agents = h.agents.clone();
    let host = rt.as_ref().and_then(|r| r.host.clone());
    let procs = host.as_ref().map(|table| table.processes.clone()).unwrap_or_default();
    let most_tokens = procs.iter().map(|p| p.tokens).max().unwrap_or(1).max(1);
    let head_cell = |text: &str, w: f32| {
        let d = div().overflow_hidden();
        let d = if w > 0.0 { d.w(px(w)).flex_shrink_0() } else { d.flex_1() };
        d.child(cap(text.to_owned(), 9.0, t::dim()))
    };
    let table = if let Some(host) = &host {
        panel(
            format!("HOST · {} PROCESSES", procs.len()),
            Some(num(format!("table of {}", ago_ms(host.at)), 9.5, t::faint()).into_any_element()),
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
            let pid = pr.pid;
            let state = pr.state.label();
            let tokens = pr.tokens;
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
                    pr.parent.map_or("-".into(), |x| x.to_string()),
                    10.5,
                    t::faint(),
                )))
                .child(div().w(px(200.)).overflow_hidden().child(num(
                    pr.name.clone(),
                    10.5,
                    t::agent(),
                )))
                .child(div().w(px(80.)).child(num(pr.group.clone(), 10.0, t::dim())))
                .child(div().w(px(80.)).child(num(pr.priority.name(), 10.0, t::dim())))
                .child(
                    div()
                        .w(px(120.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(dot(c, true))
                        .child(num(state.replace('_', " "), 10.0, c)),
                )
                .child(div().w(px(50.)).child(num(pr.calls.to_string(), 10.5, t::text())))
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
                .child(div().w(px(60.)).child(num(format!("{:.4}", pr.usd), 10.0, t::dim())))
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
    } else {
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
    };
    let runs = rt.as_ref().map(|r| r.runs.clone()).unwrap_or_default();
    let most_calls = runs.iter().map(|r| r.calls).max().unwrap_or(1).max(1);
    let runs_el =
        panel(format!("THE JOURNAL · {} RUNS", runs.len()), None).children(runs.iter().map(|r| {
            let started = r.started_ms;
            let ended = r.ended_ms;
            let calls = r.calls;
            let syms = r.what["symbols"]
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
                .child(div().w(px(150.)).child(num(r.run.clone(), 10.0, t::faint())))
                .child(div().w(px(70.)).child(cap(
                    s(&r.what["what"]).to_uppercase(),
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
                .child(div().w(px(80.)).child(num(format!("{} ev", r.events), 10.0, t::dim())))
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
    let memory: Vec<(String, u64)> = rt
        .as_ref()
        .map(|r| r.memory.iter().map(|(k, n)| (k.clone(), *n)).collect())
        .unwrap_or_default();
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
    let rows: Vec<LogRow> = p
        .got("log")
        .and_then(|v| serde_json::from_value::<Log>(v.clone()).ok())
        .map(|log| log.rows)
        .unwrap_or_default();
    let kind = p.num("log_kind", 0.0) as usize;
    let agent = p.strs.get("log_agent").cloned().unwrap_or_default();
    let only_sym = p.flag("log_sym");
    let sym = p.h(cx).symbol.clone();
    let mut agents: Vec<String> = rows.iter().map(|r| r.agent.clone()).collect();
    agents.sort();
    agents.dedup();
    let threaded = !p.flag("log_flat");
    let rows = fold_memory(&rows);
    let shown: Vec<&Entry> = rows
        .iter()
        .filter(|entry| {
            let r = &entry.row;
            let (k, title) = (&r.kind, &r.title);
            let by_kind = match kind {
                1 => k == "call" && title.starts_with("read"),
                2 => k == "call" && title.starts_with("lesson"),
                3 => k == "call" && title.starts_with("wrote"),
                4 => k == "memory",
                5 => matches!(k.as_str(), "spawned" | "signalled" | "alarm" | "tool"),
                _ => true,
            };
            by_kind
                && (agent.is_empty() || r.agent == agent)
                && (!only_sym || r.symbol.as_deref() == Some(sym.as_str()))
        })
        .take(400)
        .collect();
    let shown: Vec<(&Entry, usize)> =
        if threaded { threads(&shown) } else { shown.into_iter().map(|r| (r, 0)).collect() };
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
        .child(chip("log-threads", "threads", threaded, None).on_click(cx.listener(
            |p, _, _, cx| {
                let v = !p.flag("log_flat");
                p.flags.insert("log_flat", v);
                p.picked = None;
                cx.notify();
            },
        )))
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
        .children(shown.into_iter().enumerate().map(|(i, (r, depth))| {
            div()
                .when(depth > 0, |d| d.ml(px(24.)).border_l_2().border_color(t::c(0.12)))
                .when(depth == 0 && i > 0 && threaded, |d| d.mt(px(4.)))
                .child(log_row(i, r, picked == Some(i), cx))
        }));
    div()
        .flex_1()
        .min_h(px(0.))
        .flex()
        .flex_col()
        .child(div().px(px(12.)).pt(px(10.)).child(filters))
        .child(scroll("agents-log", list))
        .into_any_element()
}

/// The log with each `memory asserted` row folded into the call that made it (same agent,
/// symbol and text): the call carries `remembered`, the fact's key.
fn fold_memory(rows: &[LogRow]) -> Vec<Entry> {
    let same =
        |a: &LogRow, b: &LogRow| a.agent == b.agent && a.symbol == b.symbol && a.text == b.text;
    let mut out: Vec<Entry> = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        if row.kind == "memory" && row.title.starts_with("asserted ") {
            let near = |j: usize| rows.get(j).filter(|r| r.kind == "call" && same(r, row));
            if i.checked_sub(1).and_then(near).or_else(|| near(i + 1)).is_some() {
                continue;
            }
        }
        let mut entry = Entry::from(row.clone());
        if row.kind == "call" {
            let near = |j: usize| rows.get(j).filter(|r| r.kind == "memory" && same(r, row));
            if let Some(memory) = i.checked_sub(1).and_then(near).or_else(|| near(i + 1)) {
                entry.remembered = Some(memory.title.replacen("asserted ", "", 1));
            }
        }
        out.push(entry);
    }
    out
}

/// The log, newest first, as threads: a researcher's reading of a symbol opens one and the
/// later calls on the same symbol (the audit and its lesson, a program written) hang under
/// it; the threads come newest activity first, each in its own order of time. Rows without
/// a symbol, or before any reading of theirs, stand alone.
fn threads<'a>(rows: &[&'a Entry]) -> Vec<(&'a Entry, usize)> {
    // Oldest first: each thread is its opening row and what came after it.
    let mut threads: Vec<Vec<&'a Entry>> = Vec::new();
    let mut open: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for row in rows.iter().rev() {
        let symbol = row.row.symbol.clone();
        let opens = row.row.kind == "call" && row.row.title.starts_with("read ");
        match symbol {
            Some(symbol) if opens => {
                open.insert(symbol, threads.len());
                threads.push(vec![row]);
            }
            Some(symbol) if open.contains_key(&symbol) => {
                if let Some(thread) = open.get(&symbol).and_then(|i| threads.get_mut(*i)) {
                    thread.push(row);
                }
            }
            Some(_) | None => threads.push(vec![row]),
        }
    }
    let last = |thread: &Vec<&Entry>| thread.last().map_or(0, |r| r.row.at_ms);
    // Newest activity first; a stable sort keeps the journal's order among equal times.
    let mut order: Vec<usize> = (0..threads.len()).rev().collect();
    order.sort_by_key(|i| std::cmp::Reverse(last(&threads[*i])));
    order
        .into_iter()
        .flat_map(|i| {
            threads[i]
                .iter()
                .enumerate()
                .map(|(depth, r)| (*r, usize::from(depth > 0)))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The agents' programs: who wrote each from which thesis, the gates it passed, whether it
/// trades in the paper mode; a click reads its code.
/// The gate funnel (plan V3): at each gate how many programs reached it, a bar split into
/// passed, pending and failed; under it the tries each family spent.
fn funnel(view: &GateFunnel, cx: &mut Context<Page>) -> gpui::Div {
    let programs = view.programs.max(1);
    let (stages, families) = (&view.stages, &view.families);
    let width = |n: u64| relative(n as f32 / programs as f32);
    panel("THE GATE FUNNEL", None)
        .children(stages.iter().enumerate().map(|(i, stage)| {
            let (passed, pending, failed) = (stage.passed, stage.pending, stage.failed);
            let gate = stage.gate.name();
            div()
                .id(("funnel-stage", i))
                .cursor_pointer()
                .hover(|d| d.bg(t::c(0.05)))
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.strs.insert("prog_reached", gate.to_owned());
                    (p.tab, p.sub) = (1, 0);
                    cx.notify();
                }))
                .flex()
                .items_center()
                .gap(px(10.))
                .py(px(2.))
                .child(div().w(px(90.)).child(cap(gate.to_uppercase(), 9.0, t::dim())))
                .child(
                    div()
                        .flex_1()
                        .h(px(10.))
                        .flex()
                        .bg(t::c(0.04))
                        .child(div().w(width(passed)).h_full().bg(t::up_c()))
                        .child(div().w(width(pending)).h_full().bg(t::acc_hi()))
                        .child(div().w(width(failed)).h_full().bg(t::down_c())),
                )
                .child(div().w(px(110.)).child(num(
                    format!("{passed} ✓ {pending} … {failed} ✗"),
                    10.0,
                    t::text(),
                )))
        }))
        .when(!families.is_empty(), |d| {
            d.child(div().pt(px(6.)).child(cap("TRIES BY FAMILY", 9.0, t::dim()))).children(
                families.iter().take(8).map(|family| {
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(div().w(px(220.)).overflow_hidden().child(num(
                            family.family.clone(),
                            10.0,
                            t::text(),
                        )))
                        .child(num(
                            format!("{} tries, {} distinct", family.trials, family.distinct),
                            10.0,
                            t::text_a(0.7),
                        ))
                }),
            )
        })
}

fn programs(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    let all = h.views.programs.clone();
    let in_mode = h.views.in_mode().to_vec();
    if all.is_empty() {
        return scroll(
            "agents-programs",
            nt_kit::empty(
                "No program yet",
                "norsty run write --name N --thesis T: a writer turns a thesis into one",
            ),
        );
    }
    let reached = p.strs.get("prog_reached").cloned();
    let all: Vec<ProgramRow> = match &reached {
        Some(gate) => all
            .into_iter()
            .filter(|r| {
                r.last.is_some_and(|last| last.gate.name() == gate)
                    || r.passed.iter().any(|g| g.name() == gate)
            })
            .collect(),
        None => all,
    };
    let filter_el = reached.map(|gate| {
        div().flex().items_center().gap(px(8.)).child(
            chip("prog-reached", format!("reached {gate} ✕"), true, None).on_click(cx.listener(
                |p, _, _, cx| {
                    p.strs.remove("prog_reached");
                    cx.notify();
                },
            )),
        )
    });
    let open = p.strs.get("prog_open").cloned();
    let sym = p.h(cx).symbol.clone();
    if let Some(name) = &open {
        let key = format!("{name}:{sym}");
        if p.strs.get("prog_gates_for") != Some(&key) && !p.busy("prog_gates") {
            p.strs.insert("prog_gates_for", key);
            p.data.remove("prog_gates");
            p.fetch("prog_gates", vec!["program".into(), name.clone(), sym], cx);
        }
    }
    let gate_tab = p.num("prog_gate", 0.0) as usize;
    let mut gates_el = open.as_ref().map(|_| program_gates(p, gate_tab, cx));
    scroll(
        "agents-programs",
        div().flex().flex_col().gap(px(8.)).children(filter_el).children(
            all.iter().enumerate().map(|(i, r)| {
                let name = r.name.clone();
                let id = format!("{}@{}", name, r.version);
                let trading = in_mode.contains(&id);
                let created = r.created_ms;
                let expanded = open.as_deref() == Some(name.as_str());
                let (n2, n3) = (name.clone(), name);
                div()
                    .id(("program-card", i))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(10.))
                    .border_1()
                    .border_color(if trading { t::alpha(t::up_c(), 0.5) } else { t::c(0.1) })
                    .bg(if expanded { t::c(0.04) } else { t::c(0.02) })
                    .cursor_pointer()
                    .hover(|d| d.bg(t::c(0.05)))
                    .on_click(cx.listener(move |p, _, _, cx| {
                        if p.strs.get("prog_open") == Some(&n2) {
                            p.strs.remove("prog_open");
                        } else {
                            p.strs.insert("prog_open", n2.clone());
                            p.nums.insert("prog_gate", 0.0);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(big(id, 14.0, t::text()))
                            .when(trading, |d| d.child(cap("IN THE PAPER MODE", 9.0, t::up_c())))
                            .child(div().flex_1())
                            .child(num(
                                format!("by {} · {}", r.author, t::date(created / 1000)),
                                10.0,
                                t::agent(),
                            ))
                            .child(btn(("read-code", i), "read the code").small().on_click(
                                move |_, w, cx| {
                                    cx.stop_propagation();
                                    crate::shell::open_program(cx, &n3, w);
                                },
                            )),
                    )
                    .child(pipeline(r))
                    .child(t::body(r.thesis.clone(), 11.0, t::text_a(0.75)))
                    .when(expanded, |d| d.children(gates_el.take()))
            }),
        ),
    )
}

/// The open program's gates as tabs, in the order they were reached, the last outcome of
/// each: when, what it found (its details as lines) and, at the simulation, the family's
/// tries the deflated Sharpe counted.
fn program_gates(p: &mut Page, tab: usize, cx: &mut Context<Page>) -> AnyElement {
    let answer = p.read::<ProgramView>("prog_gates");
    if let Some(e) = p.failed("prog_gates") {
        return cap(e.to_owned(), 10.0, t::down_c()).into_any_element();
    }
    let Some(v) = answer else {
        return cap("reading the gates…", 10.0, t::dim()).into_any_element();
    };
    let gates: Vec<GateRow> = super::program::latest_gates(&v.gates).into_iter().cloned().collect();
    if gates.is_empty() {
        return cap("no gate reached yet", 10.0, t::faint()).into_any_element();
    }
    let tab = tab.min(gates.len() - 1);
    let names: Vec<String> = gates
        .iter()
        .map(|g| {
            let mark = match g.outcome {
                Outcome::Passed => "✓",
                Outcome::Failed => "✕",
                Outcome::Pending => "…",
            };
            format!("{mark} {}", g.gate.name())
        })
        .collect();
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    let gate = &gates[tab];
    let outcome = super::program::outcome_name(gate.outcome);
    let c = super::program::outcome_colour(gate.outcome);
    let mut lines = Vec::new();
    detail_lines("", &gate.details, &mut lines);
    div()
        .id("program-gates")
        .flex()
        .flex_col()
        .gap(px(6.))
        .pt(px(6.))
        .border_t_1()
        .border_color(t::c(0.08))
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(segmented(
            "prog-gate-tabs",
            &labels,
            tab,
            cx.listener(|p, i: &usize, _, cx| {
                p.nums.insert("prog_gate", *i as f64);
                cx.notify();
            }),
        ))
        .child(div().flex().gap(px(10.)).child(cap(outcome.to_uppercase(), 10.0, c)).child(num(
            t::date(gate.at_ms / 1000),
            10.0,
            t::dim(),
        )))
        .children(lines.into_iter().map(|(key, value)| {
            div()
                .flex()
                .gap(px(10.))
                .child(div().w(px(170.)).flex_shrink_0().child(num(key, 10.0, t::dim())))
                .child(num(value, 10.0, t::text_a(0.85)))
        }))
        .into_any_element()
}

/// A gate's details as `key: value` lines, nested objects by a dotted key; long lists
/// summed up by their length.
fn detail_lines(prefix: &str, v: &Value, out: &mut Vec<(String, String)>) {
    let key = |k: &str| if prefix.is_empty() { k.to_owned() } else { format!("{prefix}.{k}") };
    match v {
        Value::Object(map) => {
            for (k, inner) in map {
                detail_lines(&key(k), inner, out);
            }
        }
        Value::Array(items) if items.is_empty() => out.push((prefix.to_owned(), "none".into())),
        Value::Array(items) if items.len() > 6 || items.iter().any(Value::is_object) => {
            out.push((prefix.to_owned(), format!("{} entries", items.len())));
        }
        Value::Array(items) => out.push((
            prefix.to_owned(),
            items
                .iter()
                .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_owned))
                .collect::<Vec<_>>()
                .join(", "),
        )),
        Value::Number(n) => out.push((
            prefix.to_owned(),
            n.as_f64()
                .filter(|f| f.fract() != 0.0)
                .map_or_else(|| n.to_string(), |f| format!("{f:.4}")),
        )),
        Value::String(text) => out.push((prefix.to_owned(), text.clone())),
        Value::Bool(b) => out.push((prefix.to_owned(), b.to_string())),
        Value::Null => {}
    }
}

/// The theses with their audits, and the lessons the auditor drew from them.
fn theses(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    let all = h.views.theses.clone();
    let lessons: Vec<Entry> = h
        .agent_log
        .iter()
        .filter(|r| r.title.starts_with("lesson"))
        .cloned()
        .map(Entry::from)
        .collect();
    let status = p.num("th_status", 0.0) as usize;
    let want = [
        None,
        Some(ThesisStatus::Pending),
        Some(ThesisStatus::Confirmed),
        Some(ThesisStatus::Invalidated),
    ][status.min(3)];
    let count = |status: ThesisStatus| all.iter().filter(|x| x.status == status).count();
    let (n_p, n_c, n_i) = (
        count(ThesisStatus::Pending),
        count(ThesisStatus::Confirmed),
        count(ThesisStatus::Invalidated),
    );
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
        all.iter().filter(|th| want.is_none_or(|w| th.status == w)).take(200).enumerate().map(
            |(i, th)| {
                let st = th.status.name();
                let c = match th.status {
                    ThesisStatus::Confirmed => t::up_c(),
                    ThesisStatus::Invalidated => t::down_c(),
                    ThesisStatus::Pending => t::dim(),
                };
                let up = th.direction == Direction::Up;
                let sym = th.symbol.clone();
                let s2 = sym.clone();
                let made = th.made_ms;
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
                            .child(num(format!("#{}", th.id), 10.0, t::faint()))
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
                                if up { "UP" } else { "DOWN" },
                                9.5,
                                if up { t::up_c() } else { t::down_c() },
                            ))
                            .child(num(
                                format!("@ {:.2} · {}", th.made_close, t::date(made / 1000)),
                                10.0,
                                t::dim(),
                            ))
                            .child(div().flex_1())
                            .child(cap(
                                format!(
                                    "{st}{}",
                                    th.moved_boxes
                                        .map(|b| format!(" · {b:+.1} boxes"))
                                        .unwrap_or_default()
                                ),
                                9.0,
                                c,
                            ))
                            .when(th.held_out, |d| d.child(cap("HELD OUT", 8.5, t::alert()))),
                    )
                    .child(t::body(th.claim.clone(), 10.5, t::text_a(0.8)))
                    .children(
                        th.lesson
                            .as_deref()
                            .map(|l| t::body(format!("lesson: {l}"), 10.5, t::acc_hi())),
                    )
            },
        ),
    );
    let groups = lesson_groups(&lessons);
    let open_group = p.strs.get("lesson_group").cloned();
    let picked = p.picked;
    let mut index = 0;
    let mut lessons_el =
        panel(format!("LESSONS · {} in {} topics", lessons.len(), groups.len()), None);
    for (g, (topic, rows)) in groups.into_iter().enumerate() {
        let wrong = rows.iter().filter(|r| r.row.title.contains("(invalidated)")).count();
        let right = rows.iter().filter(|r| r.row.title.contains("(confirmed)")).count();
        let expanded = open_group.as_deref() == Some(topic.as_str());
        let t2 = topic.clone();
        lessons_el = lessons_el.child(
            div()
                .id(("lesson-group", g))
                .flex()
                .items_center()
                .gap(px(8.))
                .py(px(4.))
                .border_b_1()
                .border_color(t::c(0.06))
                .cursor_pointer()
                .hover(|d| d.bg(t::c(0.04)))
                .on_click(cx.listener(move |p, _, _, cx| {
                    if p.strs.get("lesson_group") == Some(&t2) {
                        p.strs.remove("lesson_group");
                    } else {
                        p.strs.insert("lesson_group", t2.clone());
                    }
                    p.picked = None;
                    cx.notify();
                }))
                .child(num(if expanded { "▾" } else { "▸" }, 10.0, t::dim()))
                .child(big(topic, 12.0, t::acc_hi()))
                .child(div().flex_1())
                .child(num(format!("{}", rows.len()), 10.5, t::text()))
                .when(right > 0, |d| d.child(num(format!("{right} right"), 9.5, t::up_c())))
                .when(wrong > 0, |d| d.child(num(format!("{wrong} wrong"), 9.5, t::down_c()))),
        );
        if expanded {
            for r in rows.iter().take(40) {
                lessons_el = lessons_el.child(div().ml(px(14.)).child(log_row(
                    index,
                    r,
                    picked == Some(index),
                    cx,
                )));
                index += 1;
            }
        }
    }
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

/// The auditor's lessons grouped by the topic it named (`lesson: TOPIC (outcome)`), the
/// largest group first, each newest first.
fn lesson_groups(lessons: &[Entry]) -> Vec<(String, Vec<Entry>)> {
    let mut groups: Vec<(String, Vec<Entry>)> = Vec::new();
    for lesson in lessons {
        let topic = lesson
            .row
            .title
            .strip_prefix("lesson:")
            .map(|rest| rest.split('(').next().unwrap_or(rest).trim().to_owned())
            .filter(|topic| !topic.is_empty())
            .unwrap_or_else(|| "other".to_owned());
        match groups.iter_mut().find(|(name, _)| *name == topic) {
            Some((_, rows)) => rows.push(lesson.clone()),
            None => groups.push((topic, vec![lesson.clone()])),
        }
    }
    groups.sort_by_key(|(_, rows)| std::cmp::Reverse(rows.len()));
    groups
}

/// A tab of several views: a switch on top, the chosen view under it.
fn views(
    p: &mut Page,
    id: &'static str,
    list: &[(&str, View)],
    cx: &mut Context<Page>,
) -> AnyElement {
    let i = p.sub.min(list.len() - 1);
    let names: Vec<&str> = list.iter().map(|(name, _)| *name).collect();
    let sym = p.h(cx).symbol.clone();
    let (body, tool) = match list[i].1 {
        View::Own(render) => (render(p, cx), None),
        View::Tool(ask) => (super::research::tool(p, ask, cx), Some(ask)),
    };
    let switch = div()
        .px(px(12.))
        .pt(px(10.))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(segmented(
            id,
            &names,
            i,
            cx.listener(|p, i: &usize, _, cx| {
                p.sub = *i;
                cx.notify();
            }),
        ))
        .child(div().flex_1())
        .when(tool.is_some_and(|ask| matches!(ask, "sim" | "shadow" | "search" | "ladder")), |d| {
            d.child(num(format!("on {sym}"), 11.0, t::acc_hi()))
        });
    let body = match tool {
        // The charts take the whole height; their own lists scroll inside.
        Some("sim" | "scenarios" | "search" | "ladder") => {
            div().flex_1().min_h(px(0.)).p(px(12.)).flex().flex_col().child(body).into_any_element()
        }
        Some(_) => scroll(id, body),
        // The section's own views lay themselves out.
        None => body,
    };
    div().flex_1().min_h(px(0.)).flex().flex_col().child(switch).child(body).into_any_element()
}

/// An agent's window: what it is and does, how to start it, what it has done, what it made
/// (the writer's programs, the researcher's theses, the auditor's lessons), its processes
/// on the host and its log.
pub fn agent_window(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let name = match &p.arg {
        Some(Arg::Symbol(n)) => n.clone(),
        Some(Arg::Tab(_) | Arg::View(..)) | None => String::new(),
    };
    let h = p.h(cx);
    let Some(a) = h.agents.iter().find(|a| a.name == name).cloned() else {
        return scroll(
            "agent",
            nt_kit::empty(name.to_uppercase(), "the runtime does not list this agent"),
        );
    };
    let procs: Vec<Process> = h
        .runtime
        .as_ref()
        .and_then(|r| r.host.as_ref())
        .map(|table| {
            table.processes.iter().filter(|pr| belongs(&name, &pr.name)).cloned().collect()
        })
        .unwrap_or_default();
    let log: Vec<Entry> = h
        .agent_log
        .iter()
        .filter(|r| belongs(&name, &r.agent))
        .take(60)
        .cloned()
        .map(Entry::from)
        .collect();
    let programs: Vec<ProgramRow> = h
        .views
        .programs
        .iter()
        .filter(|r| name == "writer" && r.author.starts_with("writer"))
        .cloned()
        .collect();
    let theses: Vec<Thesis> = h
        .views
        .theses
        .iter()
        .filter(|th| {
            (name == "researcher" && th.author.starts_with("researcher"))
                || (name == "auditor" && th.status != ThesisStatus::Pending)
        })
        .take(30)
        .cloned()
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
                .child(cap(a.group.to_uppercase(), 9.5, t::dim()))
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
            let pid = pr.pid;
            let state = pr.state.label();
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(num(pid.to_string(), 10.5, t::text()))
                .child(num(pr.name.clone(), 10.5, t::agent()))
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
                let n2 = r.name.clone();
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
                        format!("{}@{}", r.name, r.version),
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
                div()
                    .flex()
                    .gap(px(10.))
                    .child(num(th.symbol.clone(), 11.0, t::acc_hi()))
                    .child(num(
                        if th.direction == Direction::Up { "up" } else { "down" },
                        10.5,
                        t::text(),
                    ))
                    .child(num(
                        th.status.name(),
                        10.0,
                        match th.status {
                            ThesisStatus::Confirmed => t::up_c(),
                            ThesisStatus::Invalidated => t::down_c(),
                            ThesisStatus::Pending => t::dim(),
                        },
                    ))
                    .child(div().flex_1().overflow_hidden().child(t::body(
                        th.claim.chars().take(120).collect::<String>(),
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

#[cfg(test)]
mod tests {
    use nt_data::proto::agents::LogRow;

    use super::{Entry, fold_memory, lesson_groups, threads};

    fn row(at: i64, kind: &str, symbol: &str, title: &str, text: &str) -> LogRow {
        LogRow {
            at,
            at_ms: at,
            run: "r".to_owned(),
            pid: 1,
            agent: "a".to_owned(),
            kind: kind.to_owned(),
            symbol: (!symbol.is_empty()).then(|| symbol.to_owned()),
            title: title.to_owned(),
            text: text.to_owned(),
            function: None,
            model: None,
            tokens: None,
            usd: None,
            ms: None,
            error: None,
        }
    }

    #[test]
    fn a_memory_row_folds_into_its_call() {
        let rows = vec![
            row(3, "memory", "AAPL", "asserted lesson:2", "noise"),
            row(2, "call", "AAPL", "lesson: noise (invalidated)", "noise"),
            row(1, "memory", "AAPL", "asserted note:1", "other"),
        ];
        let folded = fold_memory(&rows);
        assert_eq!(folded.len(), 2);
        assert_eq!(folded[0].remembered.as_deref(), Some("lesson:2"));
        assert_eq!(folded[1].row.title, "asserted note:1");
    }

    #[test]
    fn lessons_group_by_their_topic_largest_first() {
        let rows = vec![
            row(3, "call", "A", "lesson: reversal (invalidated)", ""),
            row(2, "call", "B", "lesson: noise (confirmed)", ""),
            row(1, "call", "C", "lesson: reversal (confirmed)", ""),
        ];
        let rows: Vec<Entry> = rows.into_iter().map(Entry::from).collect();
        let groups = lesson_groups(&rows);
        let sizes: Vec<(&str, usize)> =
            groups.iter().map(|(topic, rows)| (topic.as_str(), rows.len())).collect();
        assert_eq!(sizes, vec![("reversal", 2), ("noise", 1)]);
    }

    #[test]
    fn a_lesson_hangs_under_the_reading_of_its_symbol() {
        let rows = [
            row(5, "call", "AAPL", "lesson: noise (invalidated)", "x"),
            row(4, "call", "MSFT", "read MSFT: up", "y"),
            row(3, "spawned", "", "started", ""),
            row(2, "call", "AAPL", "read AAPL: down", "z"),
            row(1, "call", "TSLA", "lesson: early", "w"),
        ];
        let rows: Vec<Entry> = rows.into_iter().map(Entry::from).collect();
        let refs: Vec<&Entry> = rows.iter().collect();
        let titles: Vec<(String, usize)> =
            threads(&refs).into_iter().map(|(r, depth)| (r.row.title.clone(), depth)).collect();
        assert_eq!(
            titles,
            vec![
                ("read AAPL: down".to_owned(), 0),
                ("lesson: noise (invalidated)".to_owned(), 1),
                ("read MSFT: up".to_owned(), 0),
                ("started".to_owned(), 0),
                ("lesson: early".to_owned(), 0),
            ]
        );
    }
}
