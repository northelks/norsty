//! The candles: the headline over them, the crosshair, a selection of bars, the symbol
//! menu, and every chart key.

use std::rc::Rc;
use std::time::Duration;

use crate::data::{OrderStatus, Side, Tf};
use gpui::{
    AnyElement, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollEvent,
    Window, anchored, deferred, div, point, prelude::*, px,
};
use norsty_market::time::ny_date;
use norsty_ui::charts::{CandleSnap, EventKind, EventMark, Fill};
use norsty_ui::format::fmt_px;
use norsty_ui::theme::{self as t, big, cap, num, sign};
use norsty_ui::{btn, segmented};
use norsty_ui::{corners, frame};

use super::Market;
use super::multi;
use crate::cmds::Run;

impl Market {
    pub(super) fn headline(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub(cx);
        let s = h.symbol.clone();
        let q = h.world.quote(&s).cloned().unwrap_or_default();
        let name = h.world.symbol(&s).map(|x| x.name.clone()).unwrap_or_default();
        let live = h.is_realtime(&s);
        let loading = h.loading.contains(&s);
        // The price rolls to its new value.
        self.px_tween.set(q.px, Duration::from_millis(400));
        let shown = self.px_tween.value();
        if self.px_tween.running() {
            cx.notify();
        }
        let chg = if q.prev > 0.0 { shown / q.prev - 1.0 } else { 0.0 };
        let tfs: Vec<&str> = Tf::ALL.iter().map(|t| t.label()).collect();
        let tf_i = Tf::ALL.iter().position(|x| *x == self.tf).unwrap_or(6);
        let sym2 = s.clone();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(14.))
            .child(big(s, 30.0, t::acc_hi()).font_weight(gpui::FontWeight::MEDIUM))
            .child(
                div()
                    .id("company-link")
                    .flex()
                    .flex_col()
                    .cursor_pointer()
                    .hover(|d| d.opacity(0.8))
                    .tooltip(|w, cx| {
                        norsty_ui::overlay::tooltip_view(
                            "The company: profile, filings, news (a window)".into(),
                            w,
                            cx,
                        )
                    })
                    .on_click(
                        cx.listener(move |_, _, w, cx| crate::shell::open_company(cx, &sym2, w)),
                    )
                    .child(cap(
                        if name.is_empty() {
                            "COMPANY ›".to_string()
                        } else {
                            format!("{} ›", name.to_uppercase())
                        },
                        10.0,
                        t::text_a(0.75),
                    ))
                    .child(cap(
                        format!(
                            "{}{}",
                            if live { "REALTIME" } else { "UPDATED WHEN OPENED" },
                            if loading {
                                " · LOADING BARS…"
                            } else if q.stale && q.px > 0.0 {
                                " · OLD"
                            } else {
                                ""
                            }
                        ),
                        8.5,
                        if live { t::up_c() } else { t::faint() },
                    )),
            )
            .child(big(if shown > 0.0 { fmt_px(shown) } else { "—".into() }, 30.0, t::text()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(num(sign(shown - q.prev, 2), 12.0, t::updown(chg)))
                    .child(num(format!("{}%", sign(chg * 100.0, 2)), 12.0, t::updown(chg))),
            )
            .child(div().flex_1())
            .child(segmented(
                "tf",
                &tfs,
                tf_i,
                cx.listener(|m, i: &usize, _, cx| m.set_tf(Tf::ALL[*i], cx)),
            ))
            .child(
                btn("ext", "Ext")
                    .small()
                    .active(self.ext)
                    .tip("Pre- and post-market bars")
                    .on_click(cx.listener(|m, _, _, cx| {
                        m.ext = !m.ext;
                        m.save_prefs(cx);
                        cx.notify();
                    })),
            )
            .child(segmented(
                "grid",
                &["1×1", "2×2", "3×2"],
                multi::GRIDS.iter().position(|g| *g == self.grid).unwrap_or(0),
                cx.listener(|m, i: &usize, _, cx| {
                    m.grid = multi::GRIDS[*i];
                    cx.notify();
                }),
            ))
            .into_any_element()
    }

    fn snapshots(&mut self, cx: &mut Context<Self>) -> Rc<CandleSnap> {
        let bars = self.bars(cx);
        let h = self.hub(cx);
        let s = h.symbol.clone();
        let w = &h.world;
        let q = w.quote(&s).cloned().unwrap_or_default();
        let px_now = if q.px > 0.0 { q.px } else { bars.last().map_or(0.0, |b| b.c) };
        let fills: Vec<Fill> = w
            .orders
            .iter()
            .filter(|o| o.s == s && o.status == OrderStatus::Filled)
            .map(|o| Fill {
                t: o.filled_at.unwrap_or(o.placed),
                price: o.fill_px.unwrap_or(o.px),
                buy: o.side == Side::Buy,
                label: format!("{} {}", if o.side == Side::Buy { "BOT" } else { "SLD" }, o.qty),
            })
            .collect();
        let events: Vec<EventMark> = w
            .news_for(&s)
            .iter()
            .take(200)
            .map(|n| EventMark {
                t: n.t,
                kind: EventKind::News,
                label: n.headline.clone(),
                id: n.id,
            })
            .collect();
        let levels = self.chart_levels(cx, px_now);
        self.levels_now = levels.clone();
        let snap = CandleSnap {
            bars,
            tf: Some(self.tf),
            px: px_now,
            open: q.open,
            prev: q.prev,
            lines: Vec::new(),
            levels,
            hover_level: self.hl_c,
            hits: self.hits_c.clone(),
            bands: Vec::new(),
            quote: (self.tf.intraday() && q.bid > 0.0).then_some((q.bid, q.ask)),
            pointer: self.ptr_c,
            legend: true,
            fills,
            events,
            lights: Vec::new(),
            hover_price: self.hover_price,
            hover_t: self.hover_t,
            selection: self.selection,
            highlight: None,
        };
        if self.new_mark.running() {
            cx.notify();
        }
        Rc::new(snap)
    }

    pub(super) fn quad(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let bars = self.bars(cx);
        let (sym, px_now) = {
            let h = self.hub(cx);
            let q = h.world.px(&h.symbol);
            (h.symbol.clone(), if q > 0.0 { q } else { bars.last().map_or(0.0, |b| b.c) })
        };
        self.sync_views(&bars, &sym, px_now, w);
        let csnap = self.snapshots(cx);
        let focused = self.focus.is_focused(w);
        let s = self.hub(cx).symbol.clone();
        let code = format!("{s} · {}", self.tf.label());
        let mut body = div().flex().flex_1().min_h(px(0.)).gap(px(14.)).relative();
        // The symbol's bars are still coming: the loader in the middle says so.
        let loading = self.hub(cx).loading.contains(&s);
        let centre = |child: AnyElement| {
            div().absolute().size_full().flex().items_center().justify_center().child(
                div()
                    .px(px(28.))
                    .py(px(18.))
                    .bg(t::alpha(t::bg1(), 0.85))
                    .border_1()
                    .border_color(t::c(0.12))
                    .child(child),
            )
        };
        let demo = self.hub(cx).world.demo;
        let loader = if demo && matches!(self.tf, Tf::M1 | Tf::M5) {
            // The MVP's demo market has minutes for 15 minutes and up, not to look at alone.
            Some(centre(
                norsty_ui::empty(
                    format!("{} bars are not in the MVP", self.tf.label()),
                    "The demo market shows 15 minutes and up; connect your own Alpaca paper for every frame",
                )
                .into_any_element(),
            ))
        } else if loading {
            Some(centre(norsty_ui::candle_loader(
                "market-loading",
                None,
                120.0,
                Some(format!("Loading the bars of {s}…")),
            )))
        } else if bars.is_empty() {
            // Done loading and nothing came: say so instead of an empty chart.
            Some(centre(
                norsty_ui::empty(
                    format!("No bars for {s}"),
                    "Alpaca has none for this symbol and frame, or Data has not downloaded them",
                )
                .into_any_element(),
            ))
        } else {
            None
        };

        let cursor = self.cursor;
        body = body.child(
            div()
                .id("candles")
                .flex_1()
                .h_full()
                .min_w(px(0.))
                .relative()
                .cursor(cursor)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |m, ev: &MouseDownEvent, w, cx| {
                        w.focus(&m.focus, cx);
                        m.mouse = ev.position;
                        m.press(
                            f32::from(ev.position.x),
                            f32::from(ev.position.y),
                            ev.click_count,
                            ev.modifiers.shift,
                            w,
                            cx,
                        );
                        cx.notify();
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|m, _: &MouseUpEvent, _w, cx| {
                        m.release(cx);
                        cx.notify();
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|m, _: &MouseUpEvent, _w, cx| {
                        m.release(cx);
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |m, ev: &MouseDownEvent, w, cx| {
                        let g = m.geo_c.get();
                        let p = g.price_at(f32::from(ev.position.y));
                        let tm = g
                            .bar_at(f32::from(ev.position.x))
                            .and_then(|i| m.bars.get(i))
                            .map_or(0, |b| b.t);
                        m.open_menu(ev.position, p, tm, w, cx);
                    }),
                )
                .on_mouse_move(cx.listener(move |m, ev: &MouseMoveEvent, _, cx| {
                    m.mouse = ev.position;
                    m.moved(
                        f32::from(ev.position.x),
                        f32::from(ev.position.y),
                        ev.pressed_button == Some(MouseButton::Left),
                        cx,
                    );
                }))
                .on_scroll(cx.listener(move |m, ev: &ScrollEvent, _w, cx| {
                    let d = ev.delta.pixel_delta(px(16.));
                    m.wheel(f32::from(d.x), f32::from(d.y), f32::from(ev.position.x));
                    cx.notify();
                    cx.notify();
                }))
                .on_hover(cx.listener(|m, h: &bool, _, cx| {
                    if !*h {
                        m.hover_price = None;
                        m.hover_t = None;
                        m.ptr_c = None;
                        m.hl_c = None;
                        cx.notify();
                    }
                }))
                .child(norsty_ui::charts::candles(
                    csnap,
                    Rc::new(self.copts.clone()),
                    self.geo_c.clone(),
                )),
        );
        if focused {
            body = body.child(corners(t::acc_hi(), 10.0));
        }
        if demo {
            // Every price chart of the demo says what its prices are.
            body = body.child(
                div()
                    .absolute()
                    .top(px(8.))
                    .right(px(12.))
                    .px(px(8.))
                    .py(px(3.))
                    .border_1()
                    .border_color(t::alpha(t::mvp(), 0.7))
                    .bg(t::alpha(t::bg1(), 0.8))
                    .child(cap("SYNTHETIC DATA", 10.0, t::mvp())),
            );
        }
        // Last, so it paints over the charts it is waiting for.
        if let Some(loader) = loader {
            body = body.child(loader);
        }
        let menu = self.menu.as_ref().map(|(m, at, _, _)| {
            deferred(anchored().position(*at).snap_to_window().child(m.clone()))
                .with_priority(2)
                .into_any_element()
        });
        div()
            .id("quad")
            .key_context("Chart")
            .track_focus(&self.focus)
            .on_action(cx.listener(|m, a: &Run, w, cx| {
                if !m.run_chart(a.0, w, cx) {
                    cx.propagate();
                }
            }))
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(
                frame(
                    "Price",
                    Some(code),
                    None,
                    div().flex_1().min_h(px(0.)).flex().flex_col().child(body),
                )
                .flex_1(),
            )
            .children(menu)
            .into_any_element()
    }

    pub fn copy_selection(&mut self, cx: &mut Context<Self>) {
        let Some((a, z)) = self.selection else { return };
        let bars = self.bars(cx);
        let s = self.hub(cx).symbol.clone();
        if let (Some(b0), Some(b1)) = (bars.get(a.min(z)), bars.get(a.max(z))) {
            let text = format!(
                "--symbol {s} --tf {} --from {} --to {}",
                self.tf.label(),
                ny_date(b0.t),
                ny_date(b1.t)
            );
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            crate::shell::toast(
                cx,
                "Copied",
                "the selection as shell options",
                norsty_ui::overlay::ToastKind::Ok,
            );
        }
    }

    /// Chart keys (plan 3.3). Returns false when the key is not a chart key.
    pub fn run_chart(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let n = self.bars(cx).len();
        match id {
            "chartGrid" => {
                let i = multi::GRIDS.iter().position(|g| *g == self.grid).unwrap_or(0);
                self.grid = multi::GRIDS[(i + 1) % multi::GRIDS.len()];
                cx.notify();
            }
            "tfDown" => self.step_tf(-1, cx),
            "tfUp" => self.step_tf(1, cx),
            "zoomIn" => self.zoom(0.8, cx),
            "zoomOut" => self.zoom(1.25, cx),
            "panLeft" | "panRight" => {
                let d = if id == "panLeft" { 1 } else { -1 };
                if self.selecting {
                    if let Some((a, z)) = self.selection {
                        let z = (z as isize - d).clamp(0, n as isize - 1) as usize;
                        self.selection = Some((a, z));
                    }
                } else {
                    self.pan(d, cx);
                }
            }
            "resetView" => self.reset_view(cx),
            "selectMode" => {
                self.selecting = !self.selecting;
                if self.selecting {
                    let g = self.geo_c.get();
                    let i = g.end.saturating_sub(1);
                    self.selection = Some((i.saturating_sub(10), i));
                }
            }
            "symbolMenu" => {
                let at = if self.mouse == gpui::Point::default() {
                    point(px(600.), px(300.))
                } else {
                    self.mouse
                };
                let p = self.hover_price.unwrap_or_else(|| self.bars.last().map_or(0.0, |b| b.c));
                let tm = self.bars.last().map_or(0, |b| b.t);
                self.open_menu(at, p, tm, w, cx);
            }
            "watchToggle" => self.hub.update(cx, |h, cx| h.toggle_watch(cx)),
            "extHours" => self.ext = !self.ext,
            "selectionToShell" => self.copy_selection(cx),
            "escape" => {
                if self.menu.is_some() || self.selection.is_some() || self.news_pop.is_some() {
                    self.menu = None;
                    self.selection = None;
                    self.news_pop = None;
                    self.selecting = false;
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        self.hub.update(cx, |h, _| h.log_cmd(crate::cmds::by_id(id).map_or(id, |c| c.cli)));
        self.save_prefs(cx);
        cx.notify();
        true
    }

    pub fn focus_chart(&self, w: &mut Window, cx: &mut gpui::App) {
        w.focus(&self.focus, cx);
    }
}
