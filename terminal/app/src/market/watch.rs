//! The watchlist (2026-11-30): the user's lists and the automatic ones (the day's gainers,
//! the last 15 minutes' gainers, the volume leaders). A list has two parts: on top the
//! symbols on the stream (at most 30, the free plan's limit), below the rest, updated to
//! the latest bars when opened. A row moves between the parts with its arrow or by
//! dragging it onto the other part.

use gpui::{
    AnyElement, ClickEvent, Context, MouseButton, MouseDownEvent, Window, div, prelude::*, px,
};
use norsty_market::sessions::{self, Day, Session};
use norsty_ui::frame;
use norsty_ui::theme::{self as t, cap, num, sign};
use norsty_ui::{BadgeKind, Icon, badge, icon, icon_btn};

use super::Market;
use crate::hub::MAX_REALTIME;

fn vol(v: f64) -> String {
    if v >= 1e9 {
        format!("{:.1}B", v / 1e9)
    } else if v >= 1e6 {
        format!("{:.1}M", v / 1e6)
    } else if v >= 1e3 {
        format!("{:.0}K", v / 1e3)
    } else {
        format!("{v:.0}")
    }
}

/// A row dragged between the two parts of the list.
#[derive(Clone)]
pub struct DragRow(pub String);

impl Render for DragRow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px(px(8.)).py(px(3.)).bg(t::bg1()).border_1().border_color(t::acc()).child(num(
            self.0.clone(),
            13.0,
            t::acc_hi(),
        ))
    }
}

/// One row's numbers: the last price, the day's change, the last 15 minutes' change (from
/// the minute bars when they are in), the relative volume and the volume.
struct Row {
    s: String,
    px: f64,
    chg: f64,
    chg15: Option<f64>,
    rvol: f64,
    volume: f64,
    stale: bool,
    held: bool,
}

const SIZE: f32 = 13.0;

impl Market {
    /// The field under the list: what is typed is searched among the tickers that exist
    /// (Alpaca's tradable list); a hit, clicked or taken with Enter, joins the open list (or
    /// the first list of the user's own when the open one fills itself). Nothing else does.
    fn add_field(&mut self, cx: &mut Context<Self>) -> gpui::Entity<norsty_ui::input::TextInput> {
        if let Some((i, _)) = &self.add_input {
            return i.clone();
        }
        let i = cx.new(|cx| norsty_ui::input::TextInput::new(cx, "+ Add ticker: search"));
        let sub = cx.subscribe(
            &i,
            |m: &mut Market, input, e: &norsty_ui::input::InputEvent, cx| match e {
                norsty_ui::input::InputEvent::Changed(text) => {
                    let q = text.trim().to_uppercase();
                    m.search_tickers(q, cx);
                }
                norsty_ui::input::InputEvent::Submit(_) => {
                    if let Some((s, _)) = m.add_hits.first().cloned() {
                        m.add_ticker(&s, cx);
                        input.update(cx, |i, cx| i.set_text("", cx));
                    }
                }
                norsty_ui::input::InputEvent::Cancel => {
                    input.update(cx, |i, cx| i.set_text("", cx));
                    m.add_hits.clear();
                    cx.notify();
                }
                norsty_ui::input::InputEvent::Up
                | norsty_ui::input::InputEvent::Down
                | norsty_ui::input::InputEvent::Tab
                | norsty_ui::input::InputEvent::Focus
                | norsty_ui::input::InputEvent::Blur => {}
            },
        );
        self.add_input = Some((i.clone(), sub));
        i
    }

    fn search_tickers(&mut self, q: String, cx: &mut Context<Self>) {
        self.add_q = q.clone();
        if q.is_empty() {
            self.add_hits.clear();
            self._add_job = None;
            cx.notify();
            return;
        }
        let wanted = norsty_proto::params::Assets { query: q.clone(), limit: Some(8) };
        let rx = crate::feed::call::<norsty_proto::methods::DataAssets>(&wanted);
        self._add_job = Some(cx.spawn(async move |m, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(60)).await;
                match rx.try_recv() {
                    Ok(r) => {
                        let hits: Vec<(String, String)> = r
                            .ok()
                            .map(|assets| {
                                assets
                                    .items
                                    .into_iter()
                                    .map(|a| (a.symbol, a.name.unwrap_or_default()))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let stale = m.update(cx, |m, cx| {
                            if m.add_q == q {
                                m.add_hits = hits;
                                cx.notify();
                            }
                        });
                        if stale.is_err() {
                            eprintln!("watch: the market view is gone");
                        }
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
        }));
    }

    fn add_ticker(&mut self, s: &str, cx: &mut Context<Self>) {
        let h = self.hub(cx);
        let target = if h.world.lists.get(h.list).is_some_and(|l| !l.auto) {
            h.list
        } else {
            h.world.lists.iter().position(|l| !l.auto).unwrap_or(0)
        };
        let name = self.hub.update(cx, |h, cx| {
            let n = h.add_to(s, target, cx);
            h.set_symbol(s, cx);
            n
        });
        self.add_hits.clear();
        self.add_q.clear();
        if let Some(n) = name {
            crate::shell::toast(
                cx,
                "Added",
                &format!("{s} to \"{n}\""),
                norsty_ui::overlay::ToastKind::Ok,
            );
        }
        cx.notify();
    }

    /// The hits of the add field, over it.
    fn add_hits_el(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.add_q.is_empty() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .border_1()
                .border_color(t::c(0.16))
                .bg(t::bg1())
                .when(self.add_hits.is_empty(), |d| {
                    d.child(div().px(px(8.)).py(px(4.)).child(num(
                        "searching… only real tickers are added",
                        10.5,
                        t::faint(),
                    )))
                })
                .children(self.add_hits.iter().enumerate().map(|(i, (s, name))| {
                    let s2 = s.clone();
                    div()
                        .id(("add-hit", i))
                        .flex()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(3.))
                        .cursor_pointer()
                        .when(i == 0, |d| d.bg(t::c(0.06)))
                        .hover(|d| d.bg(t::alpha(t::acc(), 0.16)))
                        .child(div().w(px(60.)).flex_shrink_0().child(num(
                            s.clone(),
                            12.0,
                            t::acc_hi(),
                        )))
                        .child(div().min_w(px(0.)).overflow_hidden().child(num(
                            name.clone(),
                            10.5,
                            t::text_a(0.6),
                        )))
                        .on_click(cx.listener(move |m, _, _, cx| {
                            m.add_ticker(&s2, cx);
                            if let Some((i, _)) = &m.add_input {
                                i.update(cx, |i, cx| i.set_text("", cx));
                            }
                        }))
                }))
                .into_any_element(),
        )
    }

    fn rows(&self, syms: &[String], cx: &Context<Self>) -> Vec<Row> {
        let h = self.hub(cx);
        let w = &h.world;
        let now = crate::data::now();
        // The share of the regular session gone, for the relative volume at this time of day.
        let day = Day::of(now);
        let gone = if sessions::session(now) == Session::Regular {
            ((now - day.open) as f64 / (day.close - day.open) as f64).clamp(0.05, 1.0)
        } else {
            1.0
        };
        syms.iter()
            .map(|s| {
                let q = w.quote(s).cloned().unwrap_or_default();
                let m = w.minutes(s);
                // The demo plays its day behind the clock on the wall: its last minute is new.
                let chg15 = m.last().filter(|b| w.demo || now - b.t < 30 * 60).and_then(|last| {
                    let back = m.iter().rev().find(|b| b.t <= last.t - 15 * 60)?;
                    (back.c > 0.0).then(|| last.c / back.c - 1.0)
                });
                // Today's volume against the average of the last 20 whole days.
                let days = w.daily(s);
                let past: Vec<f64> =
                    days.iter().rev().filter(|b| b.t < day.start).take(20).map(|b| b.v).collect();
                let avg = if past.len() >= 5 {
                    past.iter().sum::<f64>() / past.len() as f64
                } else {
                    0.0
                };
                let rvol =
                    if avg > 0.0 && q.volume > 0.0 { q.volume / (avg * gone) } else { q.rvol };
                Row {
                    s: s.clone(),
                    px: q.px,
                    chg: if q.prev > 0.0 { q.px / q.prev - 1.0 } else { 0.0 },
                    chg15,
                    rvol,
                    volume: q.volume,
                    stale: q.stale,
                    held: w.positions.iter().any(|p| p.s == *s),
                }
            })
            .collect()
    }

    fn sort_rows(&self, rows: &mut [Row]) {
        if let Some((col, asc)) = self.watch_sort {
            rows.sort_by(|a, b| {
                let k = |r: &Row| match col {
                    1 => r.px,
                    2 => r.chg,
                    3 => r.chg15.unwrap_or(f64::MIN),
                    5 => r.rvol,
                    _ => r.volume,
                };
                let o = if col == 0 { a.s.cmp(&b.s) } else { k(a).total_cmp(&k(b)) };
                if asc { o } else { o.reverse() }
            });
        }
    }

    /// One part of the list: its heading and rows; a row dropped on it moves here.
    fn part(
        &mut self,
        rows: Vec<Row>,
        top: bool,
        movable: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let focus = self.hub(cx).symbol.clone();
        let realtime = self.hub(cx).world.realtime.clone();
        let stream_live = self.hub(cx).world.stream.0 == "live";
        let n = rows.len();
        let title = if top {
            format!("REALTIME · {n}/{MAX_REALTIME}")
        } else {
            format!("NOT REALTIME · {n} · updated when opened")
        };
        div()
            .id(if top { "watch-top" } else { "watch-rest" })
            .flex()
            .flex_col()
            .on_drop(cx.listener(move |m, d: &DragRow, _, cx| {
                let s = d.0.clone();
                let full = !m.hub.update(cx, |h, cx| h.move_realtime(&s, top, cx));
                if full && top {
                    crate::shell::toast(
                        cx,
                        "Realtime is full",
                        "30 symbols at most: move one down first",
                        norsty_ui::overlay::ToastKind::Warn,
                    );
                }
            }))
            .drag_over::<DragRow>(|d, _, _, _| d.bg(t::alpha(t::acc(), 0.08)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(4.))
                    .py(px(4.))
                    .mt(px(if top { 0. } else { 6. }))
                    .border_b_1()
                    .border_color(t::c(0.1))
                    .child(div().size(px(6.)).rounded_full().bg(if top && stream_live {
                        t::up_c()
                    } else if top {
                        t::alert()
                    } else {
                        t::faint()
                    }))
                    .child(cap(title, 9.5, if top { t::acc_hi() } else { t::dim() })),
            )
            .child(
                div()
                    .id(if top { "watch-top-rows" } else { "watch-rest-rows" })
                    .flex()
                    .flex_col()
                    .children(rows.into_iter().enumerate().map(|(i, r)| {
                        let on = r.s == focus;
                        let live = realtime.contains(&r.s);
                        let (s2, s3, s4) = (r.s.clone(), r.s.clone(), r.s.clone());
                        div()
                            .id((if top { "wt" } else { "wr" }, i))
                            .group("watch-row")
                            .flex()
                            .items_center()
                            .px(px(4.))
                            .py(px(4.))
                            .border_1()
                            .border_color(if on { t::c(0.55) } else { t::c(0.0) })
                            .when(on, |d| d.bg(t::c(0.10)))
                            .when(!on, |d| d.hover(|s| s.bg(t::c(0.05))))
                            .cursor_pointer()
                            .relative()
                            .child(norsty_ui::hints::mark(format!("sym:{}", r.s)))
                            .when(movable, |d| {
                                d.on_drag(DragRow(r.s.clone()), |row, _, _, cx| {
                                    cx.new(|_| row.clone())
                                })
                            })
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |m, e: &MouseDownEvent, w, cx| {
                                    cx.stop_propagation();
                                    m.row_menu(&s3, e.position, w, cx);
                                }),
                            )
                            .on_click(cx.listener(move |m, _, w, cx| {
                                m.hub.update(cx, |h, cx| h.set_symbol(&s2, cx));
                                m.focus_chart(w, cx);
                            }))
                            .child(
                                div()
                                    .w(px(78.))
                                    .flex()
                                    .items_center()
                                    .child(if r.held {
                                        div().w(px(3.)).h(px(12.)).mr(px(5.)).bg(t::acc())
                                    } else {
                                        div().w(px(8.))
                                    })
                                    .child(num(
                                        r.s.clone(),
                                        SIZE + 0.5,
                                        if on { t::acc_hi() } else { t::text() },
                                    ))
                                    .when(top && !live && stream_live, |d| {
                                        d.child(div().ml(px(4.)).size(px(4.)).bg(t::faint()))
                                    }),
                            )
                            .child(div().w(px(70.)).flex().justify_end().child(num(
                                if r.px > 0.0 { format!("{:.2}", r.px) } else { "—".into() },
                                SIZE,
                                t::text_a(0.88),
                            )))
                            .child(div().w(px(62.)).flex().justify_end().child(num(
                                format!("{}%", sign(r.chg * 100.0, 2)),
                                SIZE - 0.5,
                                t::updown(r.chg),
                            )))
                            .child(div().w(px(56.)).flex().justify_end().child(
                                num(
                                    r.chg15.map_or("—".into(), |c| {
                                        format!("{}%", sign(c * 100.0, 2))
                                    }),
                                    SIZE - 1.0,
                                    r.chg15.map_or(t::faint(), t::updown),
                                ),
                            ))
                            .child(div().w(px(46.)).flex().justify_end().child(num(
                                if r.rvol > 0.0 {
                                    format!("{:.1}×", r.rvol)
                                } else {
                                    "—".into()
                                },
                                SIZE - 1.0,
                                if r.rvol >= 2.0 {
                                    t::acc_hi()
                                } else if r.rvol > 0.0 {
                                    t::text_a(0.7)
                                } else {
                                    t::faint()
                                },
                            )))
                            .child(div().w(px(50.)).flex().justify_end().child(num(
                                vol(r.volume),
                                SIZE - 1.0,
                                t::dim(),
                            )))
                            .child(div().flex_1())
                            .when(r.stale && r.px > 0.0, |d| {
                                d.child(badge("OLD", BadgeKind::Stale))
                            })
                            .when(movable, |d| {
                                d.child(
                                    div()
                                        .id((if top { "mv-down" } else { "mv-up" }, i))
                                        .invisible()
                                        .group_hover("watch-row", |s| s.visible())
                                        .px(px(3.))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t::c(0.12)))
                                        .tooltip(move |w, cx| {
                                            norsty_ui::overlay::tooltip_view(
                                                if top {
                                                    "Off the stream: to the lower part"
                                                } else {
                                                    "On the stream: to the realtime part"
                                                }
                                                .into(),
                                                w,
                                                cx,
                                            )
                                        })
                                        .child(icon(
                                            if top { Icon::ChevronDown } else { Icon::ChevronUp },
                                            12.0,
                                            t::acc_hi(),
                                        ))
                                        .on_click(cx.listener(move |m, _: &ClickEvent, _, cx| {
                                            cx.stop_propagation();
                                            let ok = m
                                                .hub
                                                .update(cx, |h, cx| h.move_realtime(&s4, !top, cx));
                                            if !ok && !top {
                                                crate::shell::toast(
                                                    cx,
                                                    "Realtime is full",
                                                    "30 symbols at most: move one down first",
                                                    norsty_ui::overlay::ToastKind::Warn,
                                                );
                                            }
                                        })),
                                )
                            })
                    })),
            )
            .into_any_element()
    }

    pub(super) fn watch(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let add = self.add_field(cx);
        let h = self.hub(cx);
        let li = h.list;
        let Some(list) = h.world.lists.get(li).cloned() else { return div().into_any_element() };
        let nlists = h.world.lists.len();
        let live_n = list.live.min(MAX_REALTIME).min(list.symbols.len());
        let (top, rest) = list.symbols.split_at(live_n);
        let mut top_rows = self.rows(top, cx);
        let mut rest_rows = self.rows(rest, cx);
        self.sort_rows(&mut top_rows);
        self.sort_rows(&mut rest_rows);
        let all: Vec<&Row> = top_rows.iter().chain(&rest_rows).collect();
        let (ups, downs) = (
            all.iter().filter(|r| r.chg > 0.0).count(),
            all.iter().filter(|r| r.chg < 0.0).count(),
        );
        let avg = if all.is_empty() {
            0.0
        } else {
            all.iter().map(|r| r.chg).sum::<f64>() / all.len() as f64
        };
        let head = |i: usize, label: &'static str, cx: &mut Context<Self>| {
            let arrow = match self.watch_sort {
                Some((c, true)) if c == i => " ▲",
                Some((c, false)) if c == i => " ▼",
                _ => "",
            };
            div()
                .id(("wh", i))
                .cursor_pointer()
                .child(cap(
                    format!("{label}{arrow}"),
                    9.5,
                    if arrow.is_empty() { t::dim() } else { t::acc_hi() },
                ))
                .on_click(cx.listener(move |m, _, _, cx| {
                    m.watch_sort = match m.watch_sort {
                        Some((c, a)) if c == i => Some((c, !a)),
                        _ => Some((i, false)),
                    };
                    cx.notify();
                }))
        };
        let trailing =
            div()
                .flex()
                .gap(px(2.))
                .child(
                    div()
                        .id("list-menu")
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .px(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::c(0.08)))
                        .child(cap("LISTS", 9.0, t::dim()))
                        .child(icon(Icon::ChevronDown, 10.0, t::dim()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|m, e: &MouseDownEvent, w, cx| {
                                cx.stop_propagation();
                                m.lists_menu(e.position, w, cx);
                            }),
                        ),
                )
                .child(icon_btn("list-prev", Icon::ChevronLeft, t::dim()).on_click(
                    cx.listener(|m, _, _, cx| m.hub.update(cx, |h, cx| h.step_list(-1, cx))),
                ))
                .child(num(format!("{}/{}", li + 1, nlists), 9.5, t::faint()))
                .child(icon_btn("list-next", Icon::ChevronRight, t::dim()).on_click(
                    cx.listener(|m, _, _, cx| m.hub.update(cx, |h, cx| h.step_list(1, cx))),
                ))
                .child(icon_btn("list-mgr", Icon::Gear, t::dim()).on_click(cx.listener(
                    |_, _: &ClickEvent, w, cx| crate::shell::run_with(cx, "listsManager", w),
                )))
                .into_any_element();
        let movable = !list.auto;
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .when(list.auto, |d| {
                d.child(
                    div()
                        .pb(px(4.))
                        .flex()
                        .gap(px(6.))
                        .child(badge("AUTO", BadgeKind::Info))
                        .child(t::body(list.rule.clone(), 10.5, t::faint())),
                )
            })
            .child(
                div()
                    .flex()
                    .px(px(4.))
                    .pb(px(2.))
                    .child(div().w(px(78.)).pl(px(8.)).child(head(0, "SYM", cx)))
                    .child(div().w(px(70.)).flex().justify_end().child(head(1, "LAST", cx)))
                    .child(div().w(px(62.)).flex().justify_end().child(head(2, "1D", cx)))
                    .child(div().w(px(56.)).flex().justify_end().child(head(3, "15M", cx)))
                    .child(div().w(px(46.)).flex().justify_end().child(head(5, "RVOL", cx)))
                    .child(div().w(px(50.)).flex().justify_end().child(head(4, "VOL", cx)))
                    .child(div().flex_1()),
            )
            .child(
                div()
                    .id("watch-parts")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(self.part(top_rows, true, movable, cx))
                    .child(self.part(rest_rows, false, movable, cx)),
            )
            .children(self.add_hits_el(cx))
            .child(div().pt(px(6.)).child(add))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .px(px(4.))
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(t::c(0.08))
                    .child(num(format!("▲{ups}"), 11.0, t::up_c()))
                    .child(num(format!("▼{downs}"), 11.0, t::down_c()))
                    .child(div().flex_1())
                    .child(num(format!("avg {}%", sign(avg * 100.0, 2)), 11.0, t::updown(avg))),
            );
        frame(
            &list.name,
            Some(format!(
                "{} symbols{}",
                list.symbols.len(),
                if list.auto { " · auto" } else { "" }
            )),
            Some(trailing),
            body,
        )
        .w(px(440.))
        .flex_shrink_0()
        .into_any_element()
    }
}
