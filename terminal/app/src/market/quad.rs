//! The chart pair (`market_quad.dart`, `quad_viewmodel.dart`): P&F and the candles it is
//! built from, one crosshair across both, a P&F column picks its bars on the candles and
//! a candle selection lights its columns, the morph between them, the selection's
//! statistics, the column card, the symbol menu, and every chart key.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollEvent,
    Window, anchored, deferred, div, point, prelude::*, px,
};
use norsty_pnf::{Method, ScaleKind};
use nt_charts::{CandleSnap, EventKind, EventMark, Fill, PnfSnap, fmt_px};
use nt_data::{OrderStatus, Side, Tf, cal};
use nt_kit::hud::{corners, frame};
use nt_kit::theme::{self as t, big, cap, num, sign};
use nt_kit::{Icon, btn, chip, segmented};

use super::multi;
use super::view::Which;
use super::{Column, ColumnInfo, Market, Mode};
use crate::cmds::Run;

impl Market {
    /// The third view of one chart (plan P5): the P&F chart as its token string, one chip a
    /// column, the newest last; a click picks the column (its bars light on the candles).
    fn tokens_view(
        &mut self,
        built: &Rc<std::cell::RefCell<Option<nt_charts::pnf::Built>>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(g) = built.borrow().as_ref().map(|b| norsty_pnf::sequence::Sequence::of(&b.chart))
        else {
            return div().flex_1().into_any_element();
        };
        let picked = self.picked_col;
        let last = g.tokens.len().saturating_sub(1);
        let chips = g.tokens.iter().enumerate().map(|(i, tok)| {
            let x = matches!(tok.kind, norsty_pnf::Kind::X);
            let c = if x { t::up_c() } else { t::down_c() };
            let on = picked == Some(i) || (picked.is_none() && i == last);
            div()
                .id(("gene", i))
                .px(px(5.))
                .py(px(2.))
                .cursor_pointer()
                .border_1()
                .border_color(if on { t::acc_hi() } else { t::alpha(c, 0.35) })
                .bg(t::alpha(c, if on { 0.28 } else { 0.1 }))
                .hover(|d| d.bg(t::alpha(c, 0.22)))
                .child(num(tok.text(), 12.0, if on { t::text() } else { c }))
                .on_click(cx.listener(move |m, _, _, cx| {
                    m.picked_col = Some(i);
                    cx.notify();
                }))
        });
        div()
            .id("tokens-view")
            .flex_1()
            .h_full()
            .min_w(px(0.))
            .overflow_y_scroll()
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(cap(
                format!(
                    "{} columns · X top or O bottom against the last of its kind: > higher, = level, < lower",
                    g.tokens.len()
                ),
                9.5,
                t::dim(),
            ))
            .child(div().flex().flex_wrap().gap(px(4.)).children(chips))
            .into_any_element()
    }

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
        let mode_i = match self.mode {
            Mode::Pnf => 0,
            Mode::Both => 1,
            Mode::Candles => 2,
            Mode::Tokens => 3,
        };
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
                        nt_kit::overlay::tooltip_view(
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
            .child(segmented(
                "mode",
                &["P&F", "Both", "Candles", "Tokens"],
                mode_i,
                cx.listener(|m, i: &usize, _, cx| {
                    m.set_mode([Mode::Pnf, Mode::Both, Mode::Candles, Mode::Tokens][*i], cx)
                }),
            ))
            .into_any_element()
    }

    /// P&F settings: box, reversal, method, scale, auto box, shift.
    fn pnf_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let o = self.popts.clone();
        let methods = ["close", "hl", "lh", "ohlc"];
        let mi = methods.iter().position(|m| *m == o.method.as_str()).unwrap_or(1);
        let boxes: &[f64] = if o.scale == ScaleKind::Pct {
            &[0.25, 0.5, 1.0, 2.0, 3.0]
        } else {
            &[0.25, 0.5, 1.0, 2.0, 5.0]
        };
        let bi = boxes.iter().position(|b| (*b - o.box_size).abs() < 1e-9).unwrap_or(usize::MAX);
        let blabels: Vec<String> = boxes
            .iter()
            .map(|b| if o.scale == ScaleKind::Pct { format!("{b}%") } else { format!("{b}") })
            .collect();
        let bl: Vec<&str> = blabels.iter().map(String::as_str).collect();
        let boxes = boxes.to_vec();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(cap("BOX", 8.5, t::faint()))
            .child(segmented(
                "box",
                &bl,
                bi,
                cx.listener(move |m, i: &usize, _, cx| {
                    m.popts.box_size = boxes[*i];
                    m.popts.auto_box = false;
                    m.save_prefs(cx);
                    cx.notify();
                }),
            ))
            .child(chip("autobox", "ATR", o.auto_box, None).on_click(cx.listener(|m, _, _, cx| {
                m.popts.auto_box = !m.popts.auto_box;
                m.save_prefs(cx);
                cx.notify();
            })))
            .child(cap("REV", 8.5, t::faint()))
            .child(segmented(
                "rev",
                &["1", "2", "3", "5"],
                [1, 2, 3, 5].iter().position(|r| *r == o.reversal).unwrap_or(2),
                cx.listener(|m, i: &usize, _, cx| {
                    m.popts.reversal = [1, 2, 3, 5][*i];
                    m.save_prefs(cx);
                    cx.notify();
                }),
            ))
            .child(segmented(
                "method",
                &methods,
                mi,
                cx.listener(move |m, i: &usize, _, cx| {
                    m.popts.method =
                        Method::parse(["close", "hl", "lh", "ohlc"][*i]).unwrap_or(Method::HighLow);
                    m.save_prefs(cx);
                    cx.notify();
                }),
            ))
            .child(segmented(
                "scale",
                &["LOG %", "POINTS"],
                if o.scale == ScaleKind::Pct { 0 } else { 1 },
                cx.listener(|m, i: &usize, _, cx| {
                    m.popts.scale = if *i == 0 { ScaleKind::Pct } else { ScaleKind::Fixed };
                    m.popts.box_size = 1.0;
                    m.save_prefs(cx);
                    cx.notify();
                }),
            ))
            .child(chip("analysis", "SIGNALS", o.analysis, None).on_click(cx.listener(
                |m, _, _, cx| {
                    m.popts.analysis = !m.popts.analysis;
                    cx.notify();
                },
            )))
            .child(
                chip("flip", "FLIP", self.orientation == super::Orientation::Flipped, None)
                    .on_click(cx.listener(|m, _, _, cx| {
                        m.orientation = match m.orientation {
                            super::Orientation::Upright => super::Orientation::Flipped,
                            super::Orientation::Flipped => super::Orientation::Upright,
                        };
                        cx.notify();
                    })),
            )
            .child(self.agreement_map(cx))
            .when(o.shift > 0, |d| {
                d.child(chip("shift", format!("◂ {} COLS", o.shift), true, None).on_click(
                    cx.listener(|m, _, _, cx| {
                        m.popts.shift = 0;
                        cx.notify();
                    }),
                ))
            })
            .into_any_element()
    }

    /// The RS reading of `symbol` against the benchmark from `pnf.reading` (the reading Claude
    /// gets), asked again when the bars change; its answer kept with its symbol.
    fn poll_relative(&mut self, symbol: &str, bars: usize) {
        if self.tf != Tf::D1 || symbol == super::BENCHMARK {
            return;
        }
        if let Some((_, rx)) = &self.relative_job
            && let Ok(answer) = rx.try_recv()
        {
            if let Some((asked, _)) = self.relative_job.take() {
                let read = answer.ok().map(|v| {
                    let r = &v["relative"];
                    let side = match r["last_signal"]["side"].as_str() {
                        Some("Buy") => Some(norsty_pnf::patterns::Side::Buy),
                        Some("Sell") => Some(norsty_pnf::patterns::Side::Sell),
                        Some(_) | None => None,
                    };
                    let column = match r["current_column"].as_str() {
                        Some("X") => Some(Column::X),
                        Some("O") => Some(Column::O),
                        Some(_) | None => None,
                    };
                    (side, column)
                });
                self.relative = read.map(|r| (asked.0, r));
            }
        }
        let want = (symbol.to_owned(), bars);
        if self.relative_job.is_none() && self.relative_for != want {
            self.relative_for = want.clone();
            let params = serde_json::json!({ "symbol": symbol, "benchmark": super::BENCHMARK });
            let store = crate::hub::store_of(&["bars".to_owned()]);
            self.relative_job = Some((want, crate::feed::call(store, "pnf.reading", params)));
        }
    }

    /// The trading chart and two informing charts (half the box; a one-box reversal) on one
    /// clock: each one's trend and the targets their open counts share (chapter 6).
    fn informing(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use norsty_pnf::horizons::{Drawing, Horizon, shared_targets, trends_at};
        use norsty_pnf::patterns::{Rules, Side};
        use norsty_pnf::trendlines::Trend;
        let bars = self.bars(cx);
        let o = self.popts.clone();
        let symbol = self.hub(cx).symbol.clone();
        self.poll_relative(&symbol, bars.len());
        let key = (
            symbol.clone(),
            self.tf,
            bars.len(),
            bars.last().map_or(0, |b| (b.c * 1e4) as i64),
            o.clone(),
        );
        if self.horizons_key != key {
            let (close, high, low): (Vec<f64>, Vec<f64>, Vec<f64>) = (
                bars.iter().map(|b| b.c).collect(),
                bars.iter().map(|b| b.h).collect(),
                bars.iter().map(|b| b.l).collect(),
            );
            let times: Vec<i64> = bars.iter().map(|b| b.t).collect();
            let series = norsty_pnf::Series {
                close: &close,
                high: Some(&high),
                low: Some(&low),
                open: None,
            };
            let unit = if o.scale == ScaleKind::Pct { "%" } else { "" };
            let drawings = [
                (format!("{}{unit} × {}", o.box_size, o.reversal), o.box_size, o.reversal),
                (
                    format!("{}{unit} × {}", o.box_size / 2.0, o.reversal),
                    o.box_size / 2.0,
                    o.reversal,
                ),
                (format!("{}{unit} × 1", o.box_size), o.box_size, 1),
            ];
            let horizons: Vec<Horizon> = drawings
                .iter()
                .filter_map(|(name, box_size, reversal)| {
                    let drawing = Drawing {
                        box_size: *box_size,
                        reversal: *reversal,
                        method: o.method,
                        scale: o.scale,
                    };
                    Horizon::new(name, series, &times, drawing, &Rules::default()).ok()
                })
                .collect();
            let now = times.last().copied().unwrap_or(0);
            let last = close.last().copied().unwrap_or(0.0);
            let mut shared: Vec<(Side, f64, usize)> = shared_targets(&horizons, now, 1.0)
                .into_iter()
                .filter_map(|group| {
                    let first = group.first()?;
                    let mut charts: Vec<&str> = group.iter().map(|t| t.horizon.as_str()).collect();
                    charts.sort_unstable();
                    charts.dedup();
                    let mean = group.iter().map(|t| t.price).sum::<f64>() / group.len() as f64;
                    (charts.len() >= 2).then_some((first.side, mean, charts.len()))
                })
                .collect();
            // The nearest to the price first: the next level the charts agree on.
            shared.sort_by(|a, b| (a.1 - last).abs().total_cmp(&(b.1 - last).abs()));
            self.horizons = Rc::new(super::Horizons { trends: trends_at(&horizons, now), shared });
            self.horizons_key = key;
        }
        let h = self.horizons.clone();
        let relative = self.relative.as_ref().filter(|(s, ..)| *s == symbol).map(|(_, r)| *r);
        let trend = |trend: Option<Trend>| match trend {
            Some(Trend::Bull) => ("UP", t::up_c()),
            Some(Trend::Bear) => ("DOWN", t::down_c()),
            None => ("NO LINE", t::faint()),
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(cap("CHARTS", 8.5, t::faint()))
            .children(h.trends.iter().map(|(name, tr)| {
                let (word, colour) = trend(*tr);
                div()
                    .flex()
                    .gap(px(4.))
                    .child(num(name.clone(), 9.5, t::dim()))
                    .child(cap(word, 8.5, colour))
            }))
            .children(relative.map(|(side, column)| {
                let (word, colour) = match side {
                    Some(Side::Buy) => ("BUY", t::up_c()),
                    Some(Side::Sell) => ("SELL", t::down_c()),
                    None => ("NO SIGNAL", t::faint()),
                };
                let rising = match column {
                    Some(Column::X) => " · X COLUMN",
                    Some(Column::O) => " · O COLUMN",
                    None => "",
                };
                div()
                    .flex()
                    .gap(px(4.))
                    .child(num(format!("RS vs {}", super::BENCHMARK), 9.5, t::dim()))
                    .child(cap(format!("{word}{rising}"), 8.5, colour))
            }))
            .children(h.shared.iter().take(2).map(|(side, price, charts)| {
                let colour = if *side == Side::Buy { t::up_c() } else { t::down_c() };
                cap(
                    format!("SHARED TARGET {} · {charts} CHARTS", nt_charts::fmt_px(*price)),
                    8.5,
                    colour,
                )
            }))
            .into_any_element()
    }

    /// The agreement map: the open symbol's chart at four boxes and three reversals, each
    /// cell the side of its newest signal (green buy, red sell, empty none). Many cells of
    /// one colour: the reading does not hang on the box chosen. A click takes that box and
    /// reversal.
    fn agreement_map(&mut self, cx: &mut Context<Self>) -> AnyElement {
        const BOXES: [f64; 4] = [0.5, 1.0, 2.0, 3.0];
        const REVERSALS: [i64; 3] = [1, 2, 3];
        let bars = self.bars(cx);
        let key = (
            self.hub(cx).symbol.clone(),
            self.tf,
            bars.len(),
            bars.last().map_or(0, |b| (b.c * 1e4) as i64),
        );
        if self.agreement_key != key {
            let method = self.popts.method;
            let cells = REVERSALS
                .iter()
                .flat_map(|r| BOXES.iter().map(move |b| (*b, *r)))
                .map(|(b, r)| {
                    let po = nt_charts::PnfOpts {
                        box_size: b,
                        reversal: r,
                        method,
                        scale: ScaleKind::Pct,
                        analysis: true,
                        ..Default::default()
                    };
                    let side = nt_charts::pnf::build(&bars, &po)
                        .and_then(|bt| bt.signals.iter().max_by_key(|s| s.col).map(|s| s.buy));
                    (b, r, side)
                })
                .collect();
            self.agreement = Rc::new(cells);
            self.agreement_key = key;
        }
        let cells = self.agreement.clone();
        let buys = cells.iter().filter(|c| c.2 == Some(true)).count();
        let sells = cells.iter().filter(|c| c.2 == Some(false)).count();
        let (now_box, now_rev) = (self.popts.box_size, self.popts.reversal);
        let grid = div().flex().flex_col().gap(px(1.)).children(REVERSALS.iter().map(|r| {
            let cells = cells.clone();
            div().flex().gap(px(1.)).children(
                cells
                    .iter()
                    .filter(|c| c.1 == *r)
                    .map(|&(b, r, side)| {
                        let on = (b - now_box).abs() < 1e-9 && r == now_rev;
                        div()
                            .id(gpui::SharedString::from(format!("agree-{b}-{r}")))
                            .w(px(9.))
                            .h(px(7.))
                            .cursor_pointer()
                            .bg(match side {
                                Some(true) => t::alpha(t::up_c(), 0.8),
                                Some(false) => t::alpha(t::down_c(), 0.8),
                                None => t::c(0.08),
                            })
                            .when(on, |d| d.border_1().border_color(t::text()))
                            .on_click(cx.listener(move |m, _, _, cx| {
                                m.popts.box_size = b;
                                m.popts.reversal = r;
                                m.popts.auto_box = false;
                                m.popts.scale = ScaleKind::Pct;
                                m.save_prefs(cx);
                                cx.notify();
                            }))
                    })
                    .collect::<Vec<_>>(),
            )
        }));
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(6.))
            .child(cap("AGREE", 8.5, t::faint()))
            .child(grid)
            .child(cap(
                format!("{buys} BUY · {sells} SELL"),
                8.5,
                if buys > sells {
                    t::up_c()
                } else if sells > buys {
                    t::down_c()
                } else {
                    t::dim()
                },
            ))
            .into_any_element()
    }

    fn snapshots(&mut self, cx: &mut Context<Self>) -> (Rc<CandleSnap>, Rc<PnfSnap>) {
        let bars = self.bars(cx);
        let h = self.hub(cx);
        let s = h.symbol.clone();
        let w = &h.world;
        let q = w.quote(&s).cloned().unwrap_or_default();
        let flipped = self.orientation == super::Orientation::Flipped;
        // Upside down, the real prices (the quote, fills, orders, levels) mean nothing.
        let px_now = if q.px > 0.0 && !flipped { q.px } else { bars.last().map_or(0.0, |b| b.c) };
        let fills: Vec<Fill> = w
            .orders
            .iter()
            .filter(|o| !flipped && o.s == s && o.status == OrderStatus::Filled)
            .map(|o| Fill {
                t: o.filled_at.unwrap_or(o.placed),
                price: o.fill_px.unwrap_or(o.px),
                buy: o.side == Side::Buy,
                label: format!("{} {}", if o.side == Side::Buy { "BOT" } else { "SLD" }, o.qty),
            })
            .collect();
        let news: Vec<i64> = w.news_for(&s).iter().map(|n| n.t).collect();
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
        let highlight = self.picked_col.and_then(|c| {
            let b = self.built.borrow();
            let col = b.as_ref()?.chart.columns.get(c)?;
            Some((bars.get(col.i0)?.t, bars.get(col.i1)?.t))
        });
        let sel_span =
            self.selection.and_then(|(a, z)| Some((bars.get(a.min(z))?.t, bars.get(a.max(z))?.t)));
        let (levels, bands) =
            if flipped { (Vec::new(), Vec::new()) } else { self.chart_levels(cx, px_now) };
        self.levels_now = levels.clone();
        let csnap = CandleSnap {
            bars: bars.clone(),
            tf: Some(self.tf),
            px: px_now,
            open: if flipped { 0.0 } else { q.open },
            prev: if flipped { 0.0 } else { q.prev },
            lines: Vec::new(),
            levels: levels.clone(),
            hover_level: self.hl_c,
            hits: self.hits_c.clone(),
            bands,
            quote: (!flipped && self.tf.intraday() && q.bid > 0.0).then_some((q.bid, q.ask)),
            pointer: self.ptr_c,
            legend: true,
            fills: fills.clone(),
            events,
            lights: Vec::new(),
            hover_price: self.hover_price,
            hover_t: self.hover_t,
            selection: self.selection,
            highlight,
        };
        // The live bar is not closed yet: its boxes may still go, so they are drawn in pencil.
        let pencil_from = bars
            .last()
            .filter(|b| b.t + self.tf.minutes() * 60 > nt_data::now())
            .map(|_| bars.len() - 1);
        let draw = self.new_mark.t().unwrap_or(1.0);
        if self.new_mark.running() {
            cx.notify();
        }
        let psnap = PnfSnap {
            bars,
            px: px_now,
            hover_price: self.hover_price,
            picked: self.picked_col,
            highlight: if self.cols_sel.is_some() { None } else { sel_span },
            draw_last: draw,
            prev: if flipped { 0.0 } else { q.prev },
            levels,
            hover_level: self.hl_p,
            hits: self.hits_p.clone(),
            pointer: self.ptr_p,
            cols_sel: self.cols_sel,
            news,
            fills,
            pencil_from,
        };
        (Rc::new(csnap), Rc::new(psnap))
    }

    pub(super) fn quad(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let built = self.built(cx);
        let bars = self.bars(cx);
        let (sym, px_now) = {
            let h = self.hub(cx);
            let q = h.world.px(&h.symbol);
            (h.symbol.clone(), if q > 0.0 { q } else { bars.last().map_or(0.0, |b| b.c) })
        };
        self.sync_views(&bars, &sym, px_now, w);
        let (csnap, psnap) = self.snapshots(cx);
        let focused = self.focus.is_focused(w);
        let s = self.hub(cx).symbol.clone();
        let bl = built.borrow().as_ref().map_or(String::new(), |b| {
            if self.popts.auto_box {
                format!(" · auto box {:.2}", b.box_used)
            } else {
                String::new()
            }
        });
        let code = format!("{s} · {} · {}{bl}", self.tf.label(), self.popts.label());
        let mut body = div().flex().flex_1().min_h(px(0.)).gap(px(14.)).relative();
        // The symbol's bars are still coming (any mode), or there is no P&F chart yet: the
        // X and O ladder in the middle of the charts says what is going on.
        let loading = self.hub(cx).loading.contains(&s);
        let no_pnf = self.mode != Mode::Candles && built.borrow().is_none();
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
                nt_kit::empty(
                    format!("{} bars are not in the MVP", self.tf.label()),
                    "The demo market shows 15 minutes and up; connect your own Alpaca paper for every frame",
                )
                .into_any_element(),
            ))
        } else if loading {
            Some(centre(nt_kit::pnf_loader(
                "market-loading",
                None,
                120.0,
                Some(format!("Loading the bars of {s}…")),
            )))
        } else if bars.is_empty() {
            // Done loading and nothing came: say so instead of an empty chart.
            Some(centre(
                nt_kit::empty(
                    format!("No bars for {s}"),
                    "Alpaca has none for this symbol and frame, or Data has not downloaded them",
                )
                .into_any_element(),
            ))
        } else if no_pnf {
            Some(centre(nt_kit::pnf_loader(
                "market-loading",
                None,
                120.0,
                Some(format!("Building the P&F of {s}…")),
            )))
        } else {
            None
        };

        // The morph plays over the chart area while it runs.
        let morphing = self.morph.filter(|(t0, _)| t0.elapsed() < Duration::from_millis(600));
        if let Some((t0, to_pnf)) = morphing {
            let k = (t0.elapsed().as_secs_f32() / 0.6).clamp(0.0, 1.0);
            cx.notify();
            body = body.child(div().flex_1().h_full().flex().child(nt_charts::morph::morph(
                csnap.bars.clone(),
                built,
                if to_pnf { k } else { 1.0 - k },
            )));
        } else {
            self.morph = None;
            let cursor = self.cursor;
            if self.mode == Mode::Tokens {
                body = body.child(self.tokens_view(&built, cx));
            }
            if matches!(self.mode, Mode::Pnf | Mode::Both) {
                body = body.child(
                    div()
                        .id("pnf")
                        .flex_1()
                        .h_full()
                        .min_w(px(0.))
                        .relative()
                        .cursor(cursor)
                        .on_mouse_move(cx.listener(move |m, ev: &MouseMoveEvent, _, cx| {
                            m.mouse = ev.position;
                            m.moved(
                                Which::Pnf,
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                                ev.pressed_button == Some(MouseButton::Left),
                                cx,
                            );
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |m, ev: &MouseDownEvent, w, cx| {
                                w.focus(&m.focus, cx);
                                m.mouse = ev.position;
                                m.press(
                                    Which::Pnf,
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
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |m, ev: &MouseDownEvent, w, cx| {
                                let g = m.geo_p.get();
                                let p = g.price_at(f32::from(ev.position.y));
                                let tm = m.bars.last().map_or(0, |b| b.t);
                                m.open_menu(ev.position, p, tm, w, cx);
                            }),
                        )
                        .on_scroll(cx.listener(|m, ev: &ScrollEvent, _w, cx| {
                            let d = ev.delta.pixel_delta(px(16.));
                            m.wheel(
                                Which::Pnf,
                                f32::from(d.x),
                                f32::from(d.y),
                                f32::from(ev.position.x),
                            );
                            cx.notify();
                            cx.notify();
                        }))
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
                        .on_hover(cx.listener(|m, h: &bool, _, cx| {
                            if !*h {
                                m.hover_price = None;
                                m.ptr_p = None;
                                m.hl_p = None;
                                cx.notify();
                            }
                        }))
                        .child(nt_charts::pnf(
                            psnap,
                            built,
                            Rc::new(self.popts.clone()),
                            self.geo_p.clone(),
                        ))
                        .children(self.column_card(cx)),
                );
            }
            if matches!(self.mode, Mode::Candles | Mode::Both) {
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
                                    Which::Candles,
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
                                Which::Candles,
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                                ev.pressed_button == Some(MouseButton::Left),
                                cx,
                            );
                        }))
                        .on_scroll(cx.listener(move |m, ev: &ScrollEvent, _w, cx| {
                            let d = ev.delta.pixel_delta(px(16.));
                            m.wheel(
                                Which::Candles,
                                f32::from(d.x),
                                f32::from(d.y),
                                f32::from(ev.position.x),
                            );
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
                        .child(nt_charts::candles(
                            csnap,
                            Rc::new(self.copts.clone()),
                            self.geo_c.clone(),
                        )),
                );
            }
        }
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
        let pnf_tools = if self.mode != Mode::Candles { Some(self.pnf_bar(cx)) } else { None };
        let flipped = self.orientation == super::Orientation::Flipped;
        let informing = (self.mode != Mode::Candles && self.popts.analysis && !flipped)
            .then(|| self.informing(cx));
        let tools_row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .pb(px(6.))
            .children(pnf_tools)
            .children(informing);
        let title = match self.mode {
            Mode::Pnf => "Point & figure",
            Mode::Candles => "Price",
            Mode::Both => "Point & figure · price",
            Mode::Tokens => "Tokens · sequence",
        };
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
                    title,
                    Some(code),
                    None,
                    div().flex_1().min_h(px(0.)).flex().flex_col().child(tools_row).child(body),
                )
                .flex_1(),
            )
            .children(menu)
            .into_any_element()
    }

    fn column_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let info = self.column.as_ref()?;
        let b = self.built.borrow();
        let bt = b.as_ref()?;
        let col = bt.chart.columns.get(info.col)?;
        let bars = &self.bars;
        let (b0, b1) = (bars.get(col.i0)?, bars.get(col.i1)?);
        let hi = nt_charts::pnf::price(bt, col.hi);
        let lo = nt_charts::pnf::price(bt, col.lo);
        let sig = bt.signals.iter().find(|s| s.col == info.col).map(|s| s.name);
        let n = col.i1 - col.i0 + 1;
        let vol: f64 = bars[col.i0..=col.i1.min(bars.len() - 1)].iter().map(|b| b.v).sum();
        let fmt_t = |x: i64| {
            if self.tf.intraday() { format!("{} {}", t::day(x), t::hm(x)) } else { t::date(x) }
        };
        Some(
            div()
                .absolute()
                .top(px(6.))
                .left(px(6.))
                .w(px(250.))
                .p(px(10.))
                .bg(t::alpha(t::bg1(), 0.95))
                .border_1()
                .border_color(t::c(0.4))
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(cap(
                            format!(
                                "COLUMN {} · {} · {} BOXES",
                                info.col + 1,
                                if col.is_x() { "X" } else { "O" },
                                col.size()
                            ),
                            10.0,
                            if col.is_x() { t::up_c() } else { t::down_c() },
                        ))
                        .child(div().flex_1())
                        .child(nt_kit::icon_btn("col-close", Icon::Close, t::dim()).on_click(
                            cx.listener(|m, _, _, cx| {
                                m.column = None;
                                m.picked_col = None;
                                cx.notify();
                            }),
                        )),
                )
                .child(num(format!("{} → {}", fmt_t(b0.t), fmt_t(b1.t)), 10.0, t::text_a(0.8)))
                .child(num(
                    format!("{} → {} · {n} bars", fmt_px(lo), fmt_px(hi)),
                    10.0,
                    t::text_a(0.8),
                ))
                .child(num(format!("volume {}", t::grouped(vol, 0)), 10.0, t::dim()))
                .children(sig.map(|s| cap(format!("SIGNAL: {s}"), 9.5, t::acc_hi())))
                .into_any_element(),
        )
    }

    pub fn copy_selection(&mut self, cx: &mut Context<Self>) {
        let Some((a, z)) = self.selection else { return };
        let bars = self.bars(cx);
        let s = self.hub(cx).symbol.clone();
        if let (Some(b0), Some(b1)) = (bars.get(a.min(z)), bars.get(a.max(z))) {
            let text = format!(
                "--symbol {s} --tf {} --from {} --to {}",
                self.tf.label(),
                cal::iso(cal::ny_day(b0.t)),
                cal::iso(cal::ny_day(b1.t))
            );
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            crate::shell::toast(
                cx,
                "Copied",
                "the selection as shell options",
                nt_kit::overlay::ToastKind::Ok,
            );
        }
    }

    /// Chart keys (plan 3.3). Returns false when the key is not a chart key.
    pub fn run_chart(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let n = self.bars(cx).len();
        match id {
            "chartCandles" => self.set_mode(Mode::Candles, cx),
            "chartGrid" => {
                let i = multi::GRIDS.iter().position(|g| *g == self.grid).unwrap_or(0);
                self.grid = multi::GRIDS[(i + 1) % multi::GRIDS.len()];
                cx.notify();
            }
            "chartPnf" => self.set_mode(Mode::Pnf, cx),
            "chartBoth" => self.set_mode(Mode::Both, cx),
            "chartTokens" => self.set_mode(Mode::Tokens, cx),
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
            "columnView" => {
                let g = self.geo_p.get();
                let col = g.col_at(f32::from(self.mouse.x)).or_else(|| {
                    self.built.borrow().as_ref().map(|b| b.chart.columns.len().saturating_sub(1))
                });
                self.picked_col = col;
                self.column = col.map(|c| ColumnInfo { col: c });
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
            "pnfAutoBox" => self.popts.auto_box = !self.popts.auto_box,
            "selectionToShell" => self.copy_selection(cx),
            "escape" => {
                if self.menu.is_some()
                    || self.column.is_some()
                    || self.selection.is_some()
                    || self.cols_sel.is_some()
                    || self.news_pop.is_some()
                {
                    self.menu = None;
                    self.column = None;
                    self.picked_col = None;
                    self.selection = None;
                    self.cols_sel = None;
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
