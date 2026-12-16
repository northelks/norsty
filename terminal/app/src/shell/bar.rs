//! The bar: the section tabs, the header with the account, the MVP window and the status line.

use super::*;

impl Shell {
    /// Puts a section in the middle and remembers it.
    pub fn set_section(&mut self, sec: Section, w: &mut Window, cx: &mut Context<Self>) {
        self.section = sec;
        self.hub.update(cx, |h, _| {
            h.prefs.section = sec.key().into();
            h.log_cmd(sec.key());
            h.save();
        });
        self.focus_market(w, cx);
        cx.notify();
    }

    /// The sections' switch in the header.
    pub(super) fn section_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let tab = |sec: Section, label: &'static str, key: &'static str, on: bool| {
            div()
                .id(SharedString::from(format!("section-{}", sec.key())))
                .flex()
                .items_center()
                .gap(px(6.))
                .h_full()
                .px(px(14.))
                .cursor_pointer()
                .border_b_2()
                .border_color(if on { t::acc_hi() } else { t::alpha(t::acc(), 0.0) })
                .when(on, |d| d.bg(t::alpha(t::acc(), 0.08)))
                .hover(|d| d.bg(t::c(0.06)))
                .child(big(label, 14.0, if on { t::text() } else { t::dim() }))
                .child(num(key, 9.0, t::faint()))
        };
        div()
            .flex()
            .h_full()
            .items_center()
            .child(
                tab(Section::Research, "RESEARCH", "⌘1", self.section == Section::Research)
                    .on_click(cx.listener(|s, _, w, cx| s.run("research", w, cx))),
            )
            .child(
                tab(Section::Agents, "AGENTS", "⌘2", self.section == Section::Agents)
                    .on_click(cx.listener(|s, _, w, cx| s.run("agents", w, cx))),
            )
            .into_any_element()
    }

    /// The balance popover: the paper account as Alpaca reports it.
    pub(super) fn balance_pop(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.read(cx);
        let wv = &h.world;
        let a = wv.account();
        let acct = wv.acct.clone().unwrap_or_default();
        let longs = wv.positions.iter().filter(|p| p.qty > 0).count();
        let shorts = wv.positions.len() - longs;
        let orders = wv.orders.iter().filter(|o| o.status == OrderStatus::Working).count();
        let row = |k: &str, v: String, c: gpui::Hsla| {
            div()
                .flex()
                .py(px(2.))
                .child(div().flex_1().child(t::body(k.to_string(), 11.5, t::text_a(0.7))))
                .child(num(v, 11.5, c))
        };
        let x = w.viewport_size().width - px(420.);
        let panel = div()
            .id("balance-pop")
            .w(px(300.))
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .bg(t::bg1())
            .border_1()
            .border_color(t::alpha(t::acc(), 0.5))
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.balance_open = false;
                cx.notify();
            }))
            .child(cap(
                format!(
                    "ALPACA PAPER · {}",
                    if acct.number.is_empty() { "—".into() } else { acct.number }
                ),
                9.0,
                t::acc_hi(),
            ))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(10.))
                    .child(num(t::money(a.equity, false), 22.0, t::text()))
                    .child(num(
                        format!("{} today", t::money(a.day_pl, true)),
                        12.0,
                        t::updown(a.day_pl),
                    )),
            )
            .child(row("Open P&L", t::money(a.open_pl, true), t::updown(a.open_pl)))
            .child(row("Cash", t::money(a.cash, false), t::text()))
            .child(row("Buying power", t::money(a.buying_power, false), t::text()))
            .child(row("Gross exposure", t::money(a.gross, false), t::text()))
            .child(row(
                "Positions",
                format!("{} · {longs} long · {shorts} short", wv.positions.len()),
                t::text(),
            ))
            .child(row("Open orders", orders.to_string(), t::text()))
            .child(row(
                "Account",
                if acct.status.is_empty() { "—".into() } else { acct.status.to_lowercase() },
                t::dim(),
            ))
            .child(t::body(
                "Orders come only from the strategies you start; the Terminal sends none.",
                10.5,
                t::faint(),
            ));
        deferred(anchored().position(point(x, px(48.))).snap_to_window().child(panel))
            .with_priority(3)
            .into_any_element()
    }

    // ── header ──────────────────────────────────────────────────────────────

    /// The title strip: the sections on the left (after the window's buttons); on the right
    /// the paper account's balance, Settings and the bell. Empty space moves the window, a
    /// double click zooms it.
    /// The MVP chip (stage D): an orange border where the time controls were; a click opens
    /// the window that says what the app is showing.
    pub(super) fn mvp_chip(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("mvp-chip")
            .flex()
            .items_center()
            .px(px(10.))
            .py(px(3.))
            .ml(px(10.))
            .border_1()
            .border_color(t::mvp())
            .bg(t::alpha(t::mvp(), if self.mvp_open { 0.22 } else { 0.08 }))
            .hover(|d| d.bg(t::alpha(t::mvp(), 0.18)))
            .cursor_pointer()
            .child(num("MVP", 10.5, t::mvp()))
            .on_click(cx.listener(|s, _, _, cx| {
                s.mvp_open = !s.mvp_open;
                cx.notify();
            }))
            .into_any_element()
    }

    /// The MVP window: the project is an MVP, what is synthetic, what the agents are, and
    /// the way to the user's own Alpaca paper (data only).
    pub(super) fn mvp_window(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let own = crate::hub::own_alpaca();
        let para = |s: &'static str| t::body(s, 12.5, t::text_a(0.86));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(para("Norsty is an MVP: a Point & Figure terminal where agents research, write strategies in a small Lisp on P&F and trade them on paper."))
            .child(if own {
                para("The market and the companies show your own Alpaca paper data. The agents still show the recorded demo run: the app carries no model.")
            } else {
                para("Everything you see is a demo for a first look. The fifty companies are real names with synthetic prices, made by a seeded model; their profiles and reports are real, from SEC EDGAR. Today's session is played live from prepared minutes and starts again at its end.")
            })
            .child(para("The agents replay a recorded run: a local model read the charts, wrote the programs you see in Agents, and the gates and the shadow judged them. Positions and orders come from an emulated broker; no order goes anywhere."))
            .child(para("Not financial advice. Paper trading only."));
        let action = if own {
            btn("mvp-demo", "Back to the demo market").on_click(
                cx.listener(|s, _, _, cx| s.hub.update(cx, |h, cx| h.use_own_alpaca(false, cx))),
            )
        } else {
            btn("mvp-connect", "Connect your own Alpaca paper").primary().on_click(cx.listener(
                |s, _, w, cx| {
                    s.mvp_open = false;
                    s.open_place("settings", w, cx);
                },
            ))
        };
        nt_kit::overlay::modal(
            "mvp-window",
            "Norsty · MVP",
            560.0,
            body,
            vec![
                btn("mvp-close", "Close")
                    .kbd("Esc")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.mvp_open = false;
                        cx.notify();
                    }))
                    .into_any_element(),
                action.into_any_element(),
            ],
        )
        .into_any_element()
    }

    pub(super) fn header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.read(cx);
        let wv = &h.world;
        let (eq, dpl) = (wv.equity(), wv.day_pl());
        let bp = wv.account().buying_power;
        let npos = wv.positions.len();
        let unread = wv.unread();
        let has_acct = wv.acct.is_some();
        let open: Vec<String> = self.desk.read(cx).keys().iter().map(|k| k.to_string()).collect();
        let is_open = |k: &str| open.iter().any(|o| o == k);
        let tabs = self.section_tabs(cx);
        div()
            .h(px(46.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .pl(px(84.))
            .pr(px(12.))
            .gap(px(8.))
            .border_b_1()
            .border_color(t::c(0.12))
            .child(tabs)
            .child(self.mvp_chip(cx))
            .child(div().flex_1().h_full().on_mouse_down(MouseButton::Left, |e, w, _| {
                if e.click_count == 2 {
                    w.zoom_window();
                } else {
                    w.start_window_move();
                }
            }))
            .child(
                div()
                    .id("balance")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(3.))
                    .border_1()
                    .border_color(if self.balance_open {
                        t::alpha(t::acc(), 0.6)
                    } else {
                        t::c(0.22)
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(t::c(0.08)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.balance_open = !s.balance_open;
                        cx.notify();
                    }))
                    .child(div().px(px(4.)).bg(t::alpha(t::acc(), 0.2)).child(cap(
                        "PAPER",
                        8.0,
                        t::acc(),
                    )))
                    .child(num(if has_acct { kshort(eq) } else { "—".into() }, 12.0, t::text()))
                    .child(num(
                        if has_acct { t::money(dpl, true) } else { String::new() },
                        11.0,
                        t::updown(dpl),
                    ))
                    .child(num(
                        format!("BP {}", if has_acct { kshort(bp) } else { "—".into() }),
                        9.5,
                        t::dim(),
                    ))
                    .child(num(format!("{npos} pos."), 9.5, t::dim())),
            )
            .child(div().w(px(4.)))
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .id("settings")
                            .size(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .when(is_open("settings"), |d| d.bg(t::alpha(t::acc(), 0.16)))
                            .hover(|s| s.bg(t::c(0.08)))
                            .child(icon(
                                Icon::Gear,
                                15.0,
                                if is_open("settings") { t::acc_hi() } else { t::dim() },
                            ))
                            .tooltip(|w, cx| {
                                nt_kit::overlay::tooltip_view("Settings  ⌘,".into(), w, cx)
                            })
                            .on_click(cx.listener(|s, _, w, cx| s.run("settings", w, cx))),
                    )
                    .child(nt_kit::hints::mark("settings")),
            )
            .child(
                div()
                    .id("bell")
                    .relative()
                    .child(
                        icon_btn(
                            "bell-btn",
                            Icon::Bell,
                            if unread > 0 { t::acc_hi() } else { t::dim() },
                        )
                        .on_click(cx.listener(|s, _, w, cx| s.run("notices", w, cx))),
                    )
                    .when(unread > 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(-4.))
                                .right(px(-6.))
                                .px(px(3.))
                                .bg(t::alert())
                                .child(num(unread.to_string(), 8.5, t::bg0())),
                        )
                    }),
            )
            .into_any_element()
    }

    // ── status line ─────────────────────────────────────────────────────────

    /// The status line: New York's clock and session; the Alpaca link (the paper account and
    /// the stream); the account's day, positions and orders;
    /// on the right the agents, the kill switch and the app's icon
    /// (the splash).
    pub(super) fn status(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.read(cx);
        let wv = &h.world;
        let now = nt_data::now();
        let sess = cal::session(now);
        let (hh, mm, ss) = t::ny_hms(now);
        let fps = self.frames.len();
        let show_fps = h.prefs.frame_times;
        let (alpaca_c, alpaca_text) = match (&h.alpaca, wv.stream.0.as_str()) {
            (_, "live") if wv.demo => {
                (t::mvp(), format!("synthetic session · {}/30", wv.realtime.len()))
            }
            (None, _) => (t::faint(), "connecting…".to_string()),
            (Some(Err(error)), _) => (t::down_c(), error.chars().take(40).collect()),
            (Some(Ok(status)), _) if !status.keys => {
                (t::alert(), "no login · Settings → Alpaca".to_string())
            }
            (Some(Ok(status)), _) if !status.ok => (
                t::down_c(),
                status.error.as_deref().unwrap_or("no answer").chars().take(40).collect(),
            ),
            (Some(_), "live") => (t::up_c(), format!("stream live · {}/30", wv.realtime.len())),
            (Some(_), "") => (t::acc(), "paper ok · stream starting".to_string()),
            (Some(_), st) => (
                t::alert(),
                format!(
                    "paper ok · stream {st} {}",
                    wv.stream.1.chars().take(48).collect::<String>()
                ),
            ),
        };
        let day = wv.day_pl();
        let (np, no) = (
            wv.positions.len(),
            wv.orders.iter().filter(|o| o.status == OrderStatus::Working).count(),
        );
        let has_acct = wv.acct.is_some();
        // The agents running now against all the kinds the runtime knows.
        let agents_on = h.agents.iter().filter(|a| a.active()).count();
        let agents_n = h.agents.len();
        let halted = self.halted || wv.killed;
        let (phase, pc, next, left) = match sess {
            cal::Session::Regular => {
                let close = if cal::is_early(cal::ny_day(now)) { 13 * 60 } else { 16 * 60 };
                ("OPEN", t::up_c(), "close", (close - cal::ny_minute(now)) * 60 - ss)
            }
            cal::Session::Pre => {
                ("PRE-MARKET", t::acc(), "open", (570 - cal::ny_minute(now)) * 60 - ss)
            }
            cal::Session::Post => {
                ("AFTER HOURS", t::acc(), "close", (20 * 60 - cal::ny_minute(now)) * 60 - ss)
            }
            cal::Session::Closed => (
                "CLOSED",
                t::dim(),
                "pre",
                ((24 * 60 - cal::ny_minute(now) + 4 * 60) % (24 * 60)) * 60 - ss,
            ),
        };
        let open_now = sess == cal::Session::Regular;
        let dot = |c: gpui::Hsla, glow: bool| {
            div().size(px(7.)).rounded_full().bg(c).when(glow, |d| {
                d.shadow(vec![gpui::BoxShadow {
                    color: t::alpha(c, 0.6),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(5.),
                    spread_radius: px(0.),
                    inset: false,
                }])
            })
        };
        let part = |id: &'static str| {
            div()
                .id(id)
                .h_full()
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .border_l_1()
                .border_color(t::c(0.06))
        };
        let icon_img =
            std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, APP_ICON.to_vec()));
        div()
            .h(px(30.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .pl(px(4.))
            .bg(t::bg0())
            .border_t_1()
            .border_color(if halted { t::alpha(t::alert(), 0.8) } else { t::c(0.12) })
            .child(
                part("clock")
                    .cursor_pointer()
                    .hover(|d| d.bg(t::c(0.06)))
                    .tooltip(|w, cx| {
                        nt_kit::overlay::tooltip_view(
                            "New York time: the sessions of the day".into(),
                            w,
                            cx,
                        )
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.run("session", w, cx)))
                    .child(cap("NY", 9.0, t::dim()))
                    .child(num(format!("{hh:02}:{mm:02}:{ss:02}"), 11.5, t::text()))
                    .child(dot(pc, open_now))
                    .child(cap(phase, 9.0, pc))
                    .child(num(format!("{next} {}", fmt_left(left)), 10.5, t::dim())),
            )
            .child(
                part("st-alpaca")
                    .cursor_pointer()
                    .tooltip(|w, cx| {
                        nt_kit::overlay::tooltip_view(
                            "Alpaca: the paper account and the market data stream · Data".into(),
                            w,
                            cx,
                        )
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.run("data", w, cx)))
                    .child(dot(alpaca_c, alpaca_c == t::up_c()))
                    .child(cap(if wv.demo { "DEMO" } else { "ALPACA PAPER" }, 9.0, t::text_a(0.8)))
                    .child(num(alpaca_text, 10.5, t::dim())),
            )
            .child(
                part("st-account")
                    .cursor_pointer()
                    .on_click(cx.listener(|s, _, w, cx| s.run("book", w, cx)))
                    .child(cap("DAY", 9.0, t::dim()))
                    .child(num(
                        if has_acct { t::money(day, true) } else { "—".into() },
                        11.0,
                        t::updown(day),
                    ))
                    .child(num(format!("{np} positions · {no} orders"), 10.5, t::text_a(0.7))),
            )
            .child(div().flex_1())
            .when(show_fps, |d| {
                d.child(part("fps").child(num(format!("{fps} fps"), 10.0, t::faint())))
            })
            .child(
                part("st-agents")
                    .cursor_pointer()
                    .on_click(cx.listener(|s, _, w, cx| s.run("agents", w, cx)))
                    .tooltip(|w, cx| {
                        nt_kit::overlay::tooltip_view("Agents: active of all".into(), w, cx)
                    })
                    .child(dot(if agents_on > 0 { t::up_c() } else { t::faint() }, agents_on > 0))
                    .child(cap("AGENTS", 9.0, t::dim()))
                    .child(num(format!("{agents_on} active / {agents_n}"), 10.5, t::text_a(0.8))),
            )
            .child(
                part("st-halt").child(
                    // As the DEBUG chip, in white; red only once halted.
                    div()
                        .id("st-halt-btn")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(2.))
                        .cursor_pointer()
                        .border_1()
                        .border_color(if halted { t::alert() } else { t::text_a(0.7) })
                        .when(halted, |d| d.bg(t::alert()))
                        .hover(|d| d.opacity(0.85))
                        .tooltip(move |w, cx| {
                            nt_kit::overlay::tooltip_view(
                                if halted {
                                    "Halted: click to resume the paper account's orders"
                                } else {
                                    "Kill switch: stop the strategies' orders (⌘⇧Esc)"
                                }
                                .into(),
                                w,
                                cx,
                            )
                        })
                        .child(icon(Icon::Kill, 10.0, if halted { t::bg0() } else { t::text() }))
                        .child(cap(
                            if halted { "HALTED · RESUME" } else { "HALT" },
                            9.0,
                            if halted { t::bg0() } else { t::text() },
                        ))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if halted {
                                s.halt(false, cx);
                            } else {
                                s.run("kill", w, cx);
                            }
                        })),
                ),
            )
            .child(
                part("about")
                    .cursor_pointer()
                    .tooltip(|w, cx| nt_kit::overlay::tooltip_view("Norsty Terminal".into(), w, cx))
                    .on_click(cx.listener(|s, _, w, cx| s.run("splash", w, cx)))
                    .child(gpui::img(icon_img).w(px(11.)).h(px(12.))),
            )
            .into_any_element()
    }
}

/// Money in short: 157.0k, 1.20M.
pub(super) fn kshort(v: f64) -> String {
    if v.abs() >= 1e6 {
        format!("{:.2}M", v / 1e6)
    } else if v.abs() >= 1e3 {
        format!("{:.1}k", v / 1e3)
    } else {
        format!("{v:.0}")
    }
}

pub(super) fn fmt_left(secs: i64) -> String {
    let s = secs.max(0);
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// The app's icon, white, for the status line (the tray's glyph).
pub(super) const APP_ICON: &[u8] = include_bytes!("../../../assets/tray/tray_36.png");
