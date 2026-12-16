//! The agents beside the chart in Research (2026-12-09): which agents there are and which
//! run now, the autonomous paper mode and its programs, what the agents said about the open
//! symbol (its theses and log) and the live log of all of them. A click on an agent opens
//! its window; on a symbol, opens the symbol; the head opens the Agents section (⌘J hides
//! the column).

use gpui::{AnyElement, Context, Hsla, div, prelude::*, px};
use nt_data::proto::agents::LogRow;
use nt_data::proto::programs::{Direction, Thesis, ThesisStatus};
use nt_kit::theme::{self as t, cap, num};

use super::Market;

fn state_colour(state: &str) -> Hsla {
    match state {
        "running" | "runnable" => t::up_c(),
        "waiting_model" => t::info(),
        "sleeping" | "blocked" => t::acc(),
        _ => t::faint(),
    }
}

fn head(title: String, right: Option<AnyElement>) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .pt(px(8.))
        .pb(px(3.))
        .border_b_1()
        .border_color(t::c(0.08))
        .child(cap(title, 9.5, t::acc_hi()))
        .child(div().flex_1())
        .children(right)
}

impl Market {
    pub(super) fn agents_side(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub(cx);
        let sym = h.symbol.clone();
        let agents = h.agents.clone();
        let running = agents.iter().filter(|a| a.active()).count();
        let auto_on = h.views.autonomous();
        let in_mode = h.views.in_mode().to_vec();
        let owner = h.views.owner(&sym).map(str::to_owned);
        let theses: Vec<Thesis> =
            h.views.theses.iter().filter(|th| th.symbol == sym).take(3).cloned().collect();
        let on_symbol: Vec<LogRow> = h
            .agent_log
            .iter()
            .filter(|r| r.symbol.as_deref() == Some(sym.as_str()))
            .take(5)
            .cloned()
            .collect();
        let live: Vec<LogRow> = h.agent_log.iter().take(24).cloned().collect();
        let never = agents.iter().filter(|a| a.runs == 0 && !a.active()).count();

        let top = div()
            .id("agents-side-head")
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .hover(|d| d.opacity(0.8))
            .on_click(|_, w, cx| crate::shell::run_with(cx, "agents", w))
            .child(cap("AGENTS", 11.0, t::text()))
            .child(div().size(px(7.)).rounded_full().bg(if running > 0 {
                t::up_c()
            } else {
                t::faint()
            }))
            .child(num(format!("{running} running of {}", agents.len()), 10.0, t::dim()))
            .child(div().flex_1())
            .child(cap("OPEN ›", 9.0, t::faint()));
        let mode = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(6.))
            .border_1()
            .border_color(if auto_on { t::alpha(t::up_c(), 0.5) } else { t::c(0.1) })
            .child(cap(
                if auto_on { "AUTONOMOUS PAPER · ON" } else { "AUTONOMOUS PAPER · OFF" },
                9.0,
                if auto_on { t::up_c() } else { t::dim() },
            ))
            .child(num(
                if in_mode.is_empty() {
                    "no program passed every gate".into()
                } else {
                    in_mode.join(" · ")
                },
                9.5,
                t::text_a(0.75),
            ));
        let roster = div().flex().flex_col().children(
            agents.iter().filter(|a| a.runs > 0 || a.active()).enumerate().map(|(i, a)| {
                let on = a.active();
                let name = a.name.clone();
                let c = if on { state_colour(&a.state) } else { t::faint() };
                div()
                    .id(("side-agent", i))
                    .flex()
                    .flex_col()
                    .py(px(3.))
                    .px(px(2.))
                    .cursor_pointer()
                    .hover(|d| d.bg(t::c(0.05)))
                    .on_click(move |_, w, cx| crate::shell::open_agent_tab(cx, &name, w))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(div().size(px(7.)).rounded_full().bg(c))
                            .child(num(a.name.clone(), 11.0, t::text()))
                            .child(cap(
                                if on { a.state.replace('_', " ") } else { "idle".into() },
                                8.0,
                                c,
                            ))
                            .child(div().flex_1())
                            .child(num(format!("{} calls", a.calls), 9.5, t::faint())),
                    )
                    .child(div().pl(px(13.)).overflow_hidden().child(num(
                        match a.last_ms {
                            Some(ms) => format!("{} · {}", a.last, t::ago(ms / 1000)),
                            None => a.last.clone(),
                        },
                        9.5,
                        t::dim(),
                    )))
            }),
        );
        let row = |i: usize, r: &LogRow, with_sym: bool, cx: &mut Context<Self>| {
            let at = r.at;
            let rs = r.symbol.clone();
            let title = r.title.clone();
            let text = r.text.clone();
            div()
                .id(("side-log", i + if with_sym { 1000 } else { 0 }))
                .flex()
                .flex_col()
                .py(px(3.))
                .border_b_1()
                .border_color(t::c(0.04))
                .when_some(rs.filter(|_| with_sym), |d, sym2| {
                    d.cursor_pointer().hover(|d| d.bg(t::c(0.05))).on_click(cx.listener(
                        move |m, _, _, cx| {
                            m.hub.update(cx, |h, cx| h.set_symbol(&sym2, cx));
                        },
                    ))
                })
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(num(t::hm(at), 9.0, t::faint()))
                        .child(num(r.agent.clone(), 9.5, t::agent()))
                        .child(div().flex_1().overflow_hidden().child(num(
                            title,
                            9.5,
                            t::text_a(0.9),
                        ))),
                )
                .when(!with_sym && !text.is_empty(), |d| {
                    d.child(t::body(
                        if text.chars().count() > 140 {
                            format!("{}…", text.chars().take(140).collect::<String>())
                        } else {
                            text
                        },
                        9.5,
                        t::text_a(0.55),
                    ))
                })
        };
        let symbol_el = div()
            .flex()
            .flex_col()
            .children(owner.map(|p| num(format!("held by {p}"), 10.0, t::up_c())))
            .children(theses.iter().map(|th| {
                let c = match th.status {
                    ThesisStatus::Confirmed => t::up_c(),
                    ThesisStatus::Invalidated => t::down_c(),
                    ThesisStatus::Pending => t::dim(),
                };
                let up = th.direction == Direction::Up;
                div()
                    .flex()
                    .flex_col()
                    .py(px(3.))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(cap(
                                if up { "THESIS UP" } else { "THESIS DOWN" },
                                8.5,
                                if up { t::up_c() } else { t::down_c() },
                            ))
                            .child(num(t::date(th.made_ms / 1000), 9.0, t::faint()))
                            .child(div().flex_1())
                            .child(cap(th.status.name(), 8.5, c)),
                    )
                    .child(t::body(
                        th.claim.chars().take(160).collect::<String>(),
                        9.5,
                        t::text_a(0.7),
                    ))
            }))
            .children(on_symbol.iter().enumerate().map(|(i, r)| row(i, r, false, cx)))
            .when(theses.is_empty() && on_symbol.is_empty(), |d| {
                d.child(t::body(format!("No agent has written about {sym} yet."), 10.0, t::faint()))
            });
        let live_el = div()
            .flex()
            .flex_col()
            .children(live.iter().enumerate().map(|(i, r)| row(i, r, true, cx)));
        div()
            .id("agents-side")
            .w(px(320.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .pl(px(10.))
            .border_l_1()
            .border_color(t::c(0.08))
            .overflow_y_scroll()
            .child(top)
            .child(mode)
            .child(roster)
            .when(never > 0, |d| {
                d.child(num(format!("{never} more have not run yet"), 9.5, t::faint()))
            })
            .child(head(format!("ON {sym}"), None))
            .child(symbol_el)
            .child(head(
                "LIVE LOG".into(),
                Some(num(format!("{}", live.len()), 9.0, t::faint()).into_any_element()),
            ))
            .child(live_el)
            .into_any_element()
    }
}
