//! The title strip: the sections, the paper account with its balance, Settings and the bell.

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
                tab(Section::Market, "MARKET", "⌘1", self.section == Section::Market)
                    .on_click(cx.listener(|s, _, w, cx| s.run("market", w, cx))),
            )
            .child(
                tab(Section::Strategies, "STRATEGIES", "⌘2", self.section == Section::Strategies)
                    .on_click(cx.listener(|s, _, w, cx| s.run("strategies", w, cx))),
            )
            .child(
                tab(Section::Agents, "AGENTS", "⌘3", self.section == Section::Agents)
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

    /// The title strip: the sections on the left (after the window's buttons); on the right
    /// the paper account's balance, Settings and the bell. Empty space moves the window, a
    /// double click zooms it.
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
                    .child(num(if has_acct { t::short(eq) } else { "—".into() }, 12.0, t::text()))
                    .child(num(
                        if has_acct { t::money(dpl, true) } else { String::new() },
                        11.0,
                        t::updown(dpl),
                    ))
                    .child(num(
                        format!("BP {}", if has_acct { t::short(bp) } else { "—".into() }),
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
                                norsty_ui::overlay::tooltip_view("Settings  ⌘,".into(), w, cx)
                            })
                            .on_click(cx.listener(|s, _, w, cx| s.run("settings", w, cx))),
                    )
                    .child(norsty_ui::hints::mark("settings")),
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
}
