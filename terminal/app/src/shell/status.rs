//! The status line.

use super::*;

impl Shell {
    /// The status line: New York's clock and session; the Alpaca link (the paper account and
    /// the stream); the account's day, positions and orders;
    /// on the right the agents, the kill switch and the app's icon (About).
    pub(super) fn status(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.read(cx);
        let wv = &h.world;
        let now = crate::data::now();
        let sess = sessions::session(now);
        let (minute, ss) = (sessions::minute(now), now.rem_euclid(60));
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
        let close = sessions::close(ny_date(now));
        let (phase, pc, next, left) = match sess {
            Session::Regular => ("OPEN", t::up_c(), "close", (close - minute) * 60 - ss),
            Session::Pre => ("PRE-MARKET", t::acc(), "open", (sessions::OPEN - minute) * 60 - ss),
            Session::Post => (
                "AFTER HOURS",
                t::acc(),
                "close",
                (close + sessions::AFTER_HOURS - minute) * 60 - ss,
            ),
            Session::Closed => (
                "CLOSED",
                t::dim(),
                "pre",
                ((24 * 60 - minute + sessions::PRE) % (24 * 60)) * 60 - ss,
            ),
        };
        let open_now = sess == Session::Regular;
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
                        norsty_ui::overlay::tooltip_view(
                            "New York time: the sessions of the day".into(),
                            w,
                            cx,
                        )
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.run("session", w, cx)))
                    .child(cap("NY", 9.0, t::dim()))
                    .child(num(t::hms(now), 11.5, t::text()))
                    .child(dot(pc, open_now))
                    .child(cap(phase, 9.0, pc))
                    .child(num(format!("{next} {}", t::left(left)), 10.5, t::dim())),
            )
            .child(
                part("st-alpaca")
                    .cursor_pointer()
                    .tooltip(|w, cx| {
                        norsty_ui::overlay::tooltip_view(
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
                        norsty_ui::overlay::tooltip_view("Agents: active of all".into(), w, cx)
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
                            norsty_ui::overlay::tooltip_view(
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
                    .tooltip(|w, cx| {
                        norsty_ui::overlay::tooltip_view("Norsty Terminal".into(), w, cx)
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.run("about", w, cx)))
                    .child(gpui::img(icon_img).w(px(11.)).h(px(12.))),
            )
            .into_any_element()
    }
}

/// The app's icon, white, for the status line (the tray's glyph).
pub(super) const APP_ICON: &[u8] = include_bytes!("../../../assets/tray/tray_36.png");
