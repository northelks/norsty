//! Candle multi-charts (plan 11.15, mock `mocks-stage-5.md` §6.3): the open ticker set in a
//! grid of candle charts on the open timeframe with the same studies. The cursor's time is
//! shared by every cell; a click makes a cell's symbol the open one.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, ClickEvent, Context, MouseMoveEvent, div, prelude::*, px};
use norsty_ui::charts::{CandleGeo, CandleOpts, CandleSnap};
use norsty_ui::format::fmt_px;
use norsty_ui::theme::{self as t, cap, num};

use super::Market;

/// The grid sizes, columns by rows.
pub const GRIDS: [(usize, usize); 3] = [(1, 1), (2, 2), (3, 2)];

impl Market {
    pub(super) fn multi(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (cols, rows) = self.grid;
        let open = self.hub(cx).symbol.clone();
        let mut symbols = self.hub(cx).list_symbols();
        // The open symbol leads, so the grid always shows it.
        symbols.retain(|s| *s != open);
        symbols.insert(0, open.clone());
        symbols.truncate(cols * rows);
        self.hub.update(cx, |h, _| h.load_grid(&symbols));
        let h = self.hub(cx);
        let cells: Vec<(String, Rc<Vec<crate::data::Bar>>, f64)> = symbols
            .iter()
            .map(|s| (s.clone(), Rc::new(h.world.bars(s, self.tf, self.ext)), h.world.px(s)))
            .collect();
        self.cells = cells
            .iter()
            .map(|(_, b, _)| (Rc::new(Cell::new(CandleGeo::default())), b.clone()))
            .collect();
        let hover_t = self.hover_t;
        let mut grid = div().flex_1().min_h(px(0.)).flex().flex_col().gap(px(4.));
        for r in 0..rows {
            let mut row = div().flex_1().min_h(px(0.)).flex().gap(px(4.));
            for c in 0..cols {
                let k = r * cols + c;
                let Some((sym, bars, px_now)) = cells.get(k).cloned() else {
                    row = row.child(div().flex_1());
                    continue;
                };
                let first = bars.iter().rev().nth(1).map_or(px_now, |b| b.c);
                let chg = if first > 0.0 { px_now / first - 1.0 } else { 0.0 };
                let geo = self.cells[k].0.clone();
                let chart = norsty_ui::charts::candles(
                    Rc::new(CandleSnap {
                        bars,
                        tf: Some(self.tf),
                        px: px_now,
                        hover_t,
                        ..Default::default()
                    }),
                    Rc::new(CandleOpts { span: 120, axis: false, ..Default::default() }),
                    geo,
                );
                let is_open = sym == open;
                let pick = sym.clone();
                row = row.child(
                    div()
                        .id(("cell", k))
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .border_1()
                        .border_color(if is_open { t::acc_hi() } else { t::c(0.14) })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .px(px(6.))
                                .py(px(2.))
                                .child(cap(
                                    format!("{sym} {}", self.tf.label()),
                                    9.0,
                                    if is_open { t::acc_hi() } else { t::dim() },
                                ))
                                .child(div().flex_1())
                                .child(num(fmt_px(px_now), 10.0, t::text()))
                                .child(num(format!("{:+.2}%", chg * 100.0), 10.0, t::updown(chg))),
                        )
                        .child(div().flex_1().min_h(px(0.)).child(chart))
                        .on_mouse_move(cx.listener(move |m, e: &MouseMoveEvent, _, cx| {
                            let (x, y) = (f32::from(e.position.x), f32::from(e.position.y));
                            let Some((geo, bars)) = m.cells.get(k) else { return };
                            let g = geo.get();
                            if !g.contains(x, y) {
                                return;
                            }
                            let t = g.bar_at(x).and_then(|i| bars.get(i)).map(|b| b.t);
                            if t != m.hover_t {
                                m.hover_t = t;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |m, _: &ClickEvent, _, cx| {
                            let s = pick.clone();
                            m.hub.update(cx, |h, cx| h.set_symbol(&s, cx));
                            cx.notify();
                        })),
                );
            }
            grid = grid.child(row);
        }
        grid.into_any_element()
    }
}
