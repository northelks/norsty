//! Under the chart (2026-11-30): the paper account's positions and orders as cards in a
//! row that scrolls sideways and the logs, in tabs (the agents moved to the Agents section); a card opens its window with the details and the agents' reasons. And the news
//! of a mark under the bars.

use crate::data::OrderStatus;
use gpui::{AnyElement, Context, MouseButton, div, prelude::*, px};
use norsty_ui::theme::{self as t, cap, num};

use super::Market;

const TABS: [&str; 3] = ["POSITIONS", "ORDERS", "LOGS"];

fn card(id: impl Into<gpui::ElementId>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .w(px(230.))
        .h_full()
        .overflow_hidden()
        .p(px(8.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .border_1()
        .border_color(t::c(0.14))
        .bg(t::c(0.03))
        .cursor_pointer()
        .hover(|d| d.border_color(t::alpha(t::acc(), 0.6)).bg(t::c(0.06)))
}

impl Market {
    pub(super) fn book(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub(cx);
        let w = &h.world;
        let open = h.symbol.clone();
        let counts = [
            w.positions.len(),
            w.orders.iter().filter(|o| o.status == OrderStatus::Working).count(),
            w.logs.len(),
        ];
        let tab = self.bottom_tab.min(2);
        let open_pl: f64 = w.positions.iter().map(|p| w.pl(p)).sum();
        let any_near = w.orders.iter().any(|o| {
            let now = w.px(&o.s);
            o.status == OrderStatus::Working
                && o.px > 0.0
                && now > 0.0
                && (o.px / now - 1.0).abs() < 0.01
        });
        let breath = {
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() % 2000) as f32;
            0.5 - 0.5 * (ms / 2000.0 * std::f32::consts::TAU).cos()
        };
        let tabs = div().flex().items_center().gap(px(2.)).children(TABS.iter().enumerate().map(
            |(i, name)| {
                let on = i == tab;
                div()
                    .id(("book-tab", i))
                    .px(px(10.))
                    .py(px(3.))
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(if on { t::acc_hi() } else { t::alpha(t::acc(), 0.0) })
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(cap(
                        format!("{name} {}", counts[i]),
                        9.5,
                        if on { t::text() } else { t::dim() },
                    ))
                    .when(i == 1 && any_near, |d| {
                        d.child(
                            div()
                                .size(px(6.))
                                .rounded_full()
                                .bg(t::alert())
                                .opacity(0.4 + 0.6 * breath),
                        )
                    })
                    .on_click(cx.listener(move |m, _, _, cx| {
                        m.bottom_tab = i;
                        cx.notify();
                    }))
            },
        ));
        let tabs = tabs.child(div().flex_1()).when(!w.positions.is_empty(), |d| {
            d.child(num(format!("open P/L {}", t::money(open_pl, true)), 10.0, t::updown(open_pl)))
        });
        let row = || div().id("book-row").flex().gap(px(8.)).h_full().overflow_x_scroll();
        let body: AnyElement = match tab {
            0 => {
                let mut ps = w.positions.clone();
                ps.sort_by(|a, b| {
                    (b.s == open).cmp(&(a.s == open)).then(w.pl(b).total_cmp(&w.pl(a)))
                });
                if ps.is_empty() {
                    norsty_ui::empty("No positions", "the paper account holds nothing now")
                        .into_any_element()
                } else {
                    row()
                        .children(ps.into_iter().enumerate().map(|(i, p)| {
                            let px_now = w.px(&p.s);
                            let pl = w.pl(&p);
                            let plp = if p.avg > 0.0 {
                                (px_now / p.avg - 1.0) * if p.qty < 0 { -1.0 } else { 1.0 }
                            } else {
                                0.0
                            };
                            let (s1, s2) = (p.s.clone(), p.s.clone());
                            card(("pos", i))
                                .when(p.s == open, |d| d.border_color(t::alpha(t::acc_hi(), 0.7)))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(num(p.s.clone(), 13.0, t::acc_hi()))
                                        .child(cap(
                                            format!(
                                                "{} {}",
                                                if p.qty < 0 { "SHORT" } else { "LONG" },
                                                p.qty.abs()
                                            ),
                                            8.5,
                                            if p.qty < 0 { t::down_c() } else { t::up_c() },
                                        ))
                                        .child(div().flex_1())
                                        .child(num(t::money(pl, true), 12.0, t::updown(pl))),
                                )
                                .child(mini_scale(&p, px_now))
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .child(num(
                                            if p.stop > 0.0 {
                                                format!("SL {}", norsty_ui::format::fmt_px(p.stop))
                                            } else {
                                                "no stop".into()
                                            },
                                            9.5,
                                            if p.stop > 0.0 { t::down_c() } else { t::alert() },
                                        ))
                                        .child(num(
                                            if p.target > 0.0 {
                                                format!(
                                                    "TP {}",
                                                    norsty_ui::format::fmt_px(p.target)
                                                )
                                            } else {
                                                "no target".into()
                                            },
                                            9.5,
                                            if p.target > 0.0 { t::up_c() } else { t::faint() },
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .child(num(
                                            format!(
                                                "{} → {}",
                                                norsty_ui::format::fmt_px(p.avg),
                                                norsty_ui::format::fmt_px(px_now)
                                            ),
                                            10.0,
                                            t::text_a(0.85),
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .gap(px(6.))
                                                .child(num(t::pct(plp, 2), 10.0, t::updown(plp)))
                                                .children(r_of(&p, px_now).map(|r| {
                                                    num(format!("{r:+.2}R"), 10.0, t::updown(r))
                                                })),
                                        ),
                                )
                                .child(num(
                                    format!(
                                        "{} · held {}",
                                        t::money(px_now * p.qty.unsigned_abs() as f64, false),
                                        p.opened.map_or("—".into(), t::ago)
                                    ),
                                    9.5,
                                    t::dim(),
                                ))
                                .children((!p.by.is_empty() || !p.strategy.is_empty()).then(|| {
                                    t::body(
                                        [p.by.as_str(), p.strategy.as_str()]
                                            .iter()
                                            .filter(|x| !x.is_empty())
                                            .copied()
                                            .collect::<Vec<_>>()
                                            .join(" · "),
                                        9.5,
                                        t::agent(),
                                    )
                                }))
                                .on_click(cx.listener(move |m, e: &gpui::ClickEvent, w, cx| {
                                    m.hub.update(cx, |h, cx| h.set_symbol(&s1, cx));
                                    if e.click_count() >= 2 {
                                        crate::shell::open_detail(cx, "position", &s1, w);
                                    }
                                }))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |_, _, w, cx| {
                                        crate::shell::open_detail(cx, "position", &s2, w);
                                    }),
                                )
                        }))
                        .into_any_element()
                }
            }
            1 => {
                let mut os: Vec<crate::data::Order> =
                    w.orders.iter().filter(|o| o.status == OrderStatus::Working).cloned().collect();
                os.extend(
                    w.orders.iter().filter(|o| o.status != OrderStatus::Working).take(20).cloned(),
                );
                if os.is_empty() {
                    norsty_ui::empty("No orders", "the strategies have sent none yet")
                        .into_any_element()
                } else {
                    row()
                        .children(os.into_iter().enumerate().map(|(i, o)| {
                            let working = o.status == OrderStatus::Working;
                            let now = w.px(&o.s);
                            // Within 1 % of the price: a dot that breathes.
                            let near = working
                                && o.px > 0.0
                                && now > 0.0
                                && (o.px / now - 1.0).abs() < 0.01;
                            let (s1, id1, id2) = (o.s.clone(), o.id.clone(), o.id.clone());
                            card(("ord", i))
                                .when(!working, |d| d.opacity(0.6))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(num(o.s.clone(), 13.0, t::acc_hi()))
                                        .child(cap(
                                            o.side.label(),
                                            8.5,
                                            if o.side == crate::data::Side::Buy {
                                                t::up_c()
                                            } else {
                                                t::down_c()
                                            },
                                        ))
                                        .child(cap(o.kind.label(), 8.5, t::dim()))
                                        .child(div().flex_1())
                                        .when(near, |d| {
                                            d.child(
                                                div()
                                                    .size(px(6.))
                                                    .rounded_full()
                                                    .bg(t::alert())
                                                    .opacity(0.5 + 0.5 * breath),
                                            )
                                        })
                                        .child(cap(
                                            o.status.label(),
                                            8.5,
                                            if working { t::acc_hi() } else { t::faint() },
                                        )),
                                )
                                .child(num(
                                    format!(
                                        "{} @ {}",
                                        o.qty,
                                        if o.px > 0.0 {
                                            norsty_ui::format::fmt_px(o.px)
                                        } else {
                                            "market".into()
                                        }
                                    ),
                                    11.0,
                                    t::text_a(0.85),
                                ))
                                .child(num(
                                    format!(
                                        "{} · {}",
                                        t::ago(o.placed),
                                        o.fill_px.map_or(String::new(), |f| format!(
                                            "filled {}",
                                            norsty_ui::format::fmt_px(f)
                                        ))
                                    ),
                                    9.5,
                                    t::dim(),
                                ))
                                .when(working, |d| {
                                    d.child(t::body(
                                        crate::places::detail::role_of(w, &o),
                                        9.5,
                                        t::acc(),
                                    ))
                                })
                                .child(t::body(o.by, 9.5, t::faint()))
                                .on_click(cx.listener(move |m, e: &gpui::ClickEvent, w, cx| {
                                    m.hub.update(cx, |h, cx| h.set_symbol(&s1, cx));
                                    if e.click_count() >= 2 {
                                        crate::shell::open_detail(cx, "order", &id1, w);
                                    }
                                }))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |_, _, w, cx| {
                                        crate::shell::open_detail(cx, "order", &id2, w);
                                    }),
                                )
                        }))
                        .into_any_element()
                }
            }
            _ => {
                let logs: Vec<crate::data::LogLine> =
                    w.logs.iter().rev().take(200).cloned().collect();
                if logs.is_empty() {
                    norsty_ui::empty("No logs", "the feed and the downloads write here")
                        .into_any_element()
                } else {
                    div()
                        .id("book-logs")
                        .flex()
                        .flex_col()
                        .h_full()
                        .overflow_y_scroll()
                        .children(logs.into_iter().map(|l| {
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(num(t::hm(l.t), 10.0, t::faint()))
                                .child(cap(
                                    l.level.label(),
                                    8.5,
                                    if matches!(
                                        l.level,
                                        crate::data::Level::Warn | crate::data::Level::Error
                                    ) {
                                        t::alert()
                                    } else {
                                        t::dim()
                                    },
                                ))
                                .child(num(l.target, 10.0, t::dim()))
                                .child(t::body(l.text, 10.5, t::text_a(0.8)))
                        }))
                        .into_any_element()
                }
            }
        };
        div()
            .h(px(168.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(4.))
            .border_t_1()
            .border_color(t::c(0.1))
            .pt(px(2.))
            .child(tabs)
            .child(div().flex_1().min_h(px(0.)).child(body))
            .into_any_element()
    }

    /// The news of the open symbol in `[t0, t1)`; false when there is none.
    pub(super) fn open_news_at(&mut self, t0: i64, t1: i64, cx: &mut Context<Self>) -> bool {
        let any = {
            let h = self.hub(cx);
            h.world.news_for(&h.symbol).iter().any(|n| n.t >= t0 && n.t < t1)
        };
        if any {
            self.news_pop = Some((t0, t1, self.mouse));
            cx.notify();
        }
        any
    }

    pub(super) fn news_card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (t0, t1, at) = self.news_pop?;
        let h = self.hub(cx);
        let items: Vec<crate::data::News> = h
            .world
            .news_for(&h.symbol)
            .into_iter()
            .filter(|n| n.t >= t0 && n.t < t1)
            .cloned()
            .collect();
        let sym = h.symbol.clone();
        Some(
            gpui::deferred(
                gpui::anchored()
                    .position(gpui::point(at.x, at.y - px(20.)))
                    .anchor(gpui::Anchor::BottomLeft)
                    .snap_to_window()
                    .child(
                        div()
                            .id("news-pop")
                            .occlude()
                            .w(px(460.))
                            .max_h(px(420.))
                            .overflow_y_scroll()
                            .p(px(12.))
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .bg(t::bg1())
                            .border_1()
                            .border_color(t::alpha(t::acc(), 0.5))
                            .shadow_lg()
                            .on_mouse_down_out(cx.listener(|m, _, _, cx| {
                                m.news_pop = None;
                                cx.notify();
                            }))
                            .child(cap(
                                format!("{sym} · NEWS · {}", t::date(t0)),
                                10.0,
                                t::acc_hi(),
                            ))
                            .children(items.into_iter().enumerate().map(|(i, n)| {
                                let url = n.url.clone();
                                div()
                                    .id(("news-item", i))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .cursor_pointer()
                                    .hover(|d| d.bg(t::c(0.05)))
                                    .child(num(
                                        format!("{} · {}", t::hm(n.t), n.source),
                                        9.5,
                                        t::dim(),
                                    ))
                                    .child(t::body(n.headline, 12.0, t::text()))
                                    .when(!n.body.is_empty(), |d| {
                                        d.child(t::body(n.body, 10.5, t::text_a(0.7)))
                                    })
                                    .on_click(move |_, _, _| {
                                        if !url.is_empty()
                                            && let Err(e) =
                                                std::process::Command::new("/usr/bin/open")
                                                    .arg(&url)
                                                    .spawn()
                                        {
                                            eprintln!("news: {e}");
                                        }
                                    })
                            })),
                    ),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }
}

/// The position's result in units of its first risk: (now − entry) / (entry − stop).
fn r_of(p: &crate::data::Position, now: f64) -> Option<f64> {
    (p.stop > 0.0 && (p.avg - p.stop).abs() > 1e-9 && now > 0.0)
        .then(|| (now - p.avg) / (p.avg - p.stop))
}

/// The stop, the entry, now and the target on a thin line, in price order whatever the
/// side: the stretch from the entry to now in the P&L's colour.
fn mini_scale(p: &crate::data::Position, now: f64) -> gpui::Div {
    let now = if now > 0.0 { now } else { p.avg };
    let direction = p.qty.signum() as f64;
    let reach = crate::places::detail::profit_reach(
        (p.stop > 0.0).then_some(p.stop),
        p.avg,
        now,
        (p.target > 0.0).then_some(p.target),
        direction,
    );
    let mut pts = vec![p.avg, now, reach];
    if p.stop > 0.0 {
        pts.push(p.stop);
    }
    if p.target > 0.0 {
        pts.push(p.target);
    }
    let lo = pts.iter().copied().fold(f64::MAX, f64::min);
    let hi = pts.iter().copied().fold(f64::MIN, f64::max);
    let at = |v: f64| if hi > lo { ((v - lo) / (hi - lo)) as f32 * 0.96 + 0.02 } else { 0.5 };
    let up = (now - p.avg) * (p.qty.signum() as f64) >= 0.0;
    let c = if up { t::up_c() } else { t::down_c() };
    let mark = |f: f32, col: gpui::Hsla, h: f32| {
        div()
            .absolute()
            .left(gpui::relative(f))
            .top(px((10.0 - h) / 2.0))
            .w(px(2.))
            .h(px(h))
            .bg(col)
    };
    let (a, b) = (at(p.avg).min(at(now)), at(p.avg).max(at(now)));
    // The room to make (entry to the target or the reach) green, the room to lose (entry to
    // the stop) red, both under the solid stretch made so far.
    let zone = |from: f64, to: f64, col: gpui::Hsla| {
        let (f0, f1) = (at(from).min(at(to)), at(from).max(at(to)));
        div()
            .absolute()
            .left(gpui::relative(f0))
            .w(gpui::relative((f1 - f0).max(0.002)))
            .top(px(3.))
            .h(px(4.))
            .bg(t::alpha(col, 0.45))
    };
    let loss_end = if p.stop > 0.0 { p.stop } else { p.avg };
    div()
        .h(px(10.))
        .w_full()
        .relative()
        .child(div().absolute().left_0().right_0().top(px(4.)).h(px(2.)).bg(t::c(0.14)))
        .child(zone(loss_end, p.avg, t::down_c()))
        .child(zone(p.avg, reach, t::up_c()))
        .child(
            div()
                .absolute()
                .left(gpui::relative(a))
                .w(gpui::relative((b - a).max(0.005)))
                .top(px(2.))
                .h(px(6.))
                .bg(c),
        )
        .when(p.stop > 0.0, |d| d.child(mark(at(p.stop), t::down_c(), 10.0)))
        .when(p.target > 0.0, |d| d.child(mark(at(p.target), t::up_c(), 10.0)))
        .child(mark(at(p.avg), t::dim(), 8.0))
        .child(mark(at(now), t::text(), 10.0))
}
