//! The Market section: watchlists on the left (the realtime top and the rest); the symbol's candles in
//! the middle; under them the paper account's positions,
//! orders and logs; on the right the stock in figures, what the strategy thinks of it, the news. Every chart action is a command,
//! so the keyboard does it all.

mod book;

mod menus;
mod multi;
mod quad;
mod side;
mod view;
mod watch;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use crate::data::{Bar, Tf};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, Pixels, Point, Render, SharedString,
    Subscription, Window, div, prelude::*, px,
};
use norsty_ui::charts::{CandleGeo, CandleOpts, Level, LevelHit, Smooth, Viewport};
use norsty_ui::motion::{Pulse, Tween};
use norsty_ui::overlay::{Entry, Menu, MenuEvent};
use norsty_ui::theme as t;

use crate::hub::{Hub, HubEvent, hub};

pub struct Market {
    hub: Entity<Hub>,
    pub focus: FocusHandle,
    pub tf: Tf,
    pub ext: bool,
    pub copts: CandleOpts,
    // Caches.
    bars: Rc<Vec<Bar>>,
    bars_key: (String, Tf, bool, u64),
    pub geo_c: Rc<Cell<CandleGeo>>,
    // Pointer state.
    pub hover_price: Option<f64>,
    pub hover_t: Option<i64>,
    pub mouse: Point<Pixels>,
    /// The candles' view, their price range and whether it fits itself.
    pub cv: Viewport,
    pub cy: Smooth,
    pub c_auto: bool,
    pub last_tick: Option<Instant>,
    view_key: (String, Tf, bool),
    pub gesture: Option<view::Gesture>,
    pub ptr_c: Option<(f32, f32)>,
    pub hl_c: Option<usize>,
    pub hits_c: Rc<RefCell<Vec<LevelHit>>>,
    pub levels_now: Vec<Level>,
    pub cursor: gpui::CursorStyle,
    /// The width the view was last fitted to.
    pub fit_c: f32,
    pub selection: Option<(usize, usize)>,
    pub selecting: bool,
    pub menu: Option<(Entity<Menu>, Point<Pixels>, f64, i64)>,
    _menu_sub: Option<Subscription>,
    pub watch_sort: Option<(usize, bool)>,
    pub new_mark: Pulse,
    pub px_tween: Tween,
    add_input: Option<(Entity<norsty_ui::input::TextInput>, Subscription)>,
    /// The add field's search: the query asked, its hits (ticker, name) and the job.
    add_q: String,
    add_hits: Vec<(String, String)>,
    _add_job: Option<gpui::Task<()>>,
    /// The tab under the chart: positions, orders, logs.
    pub bottom_tab: usize,
    /// The news of a mark under the bars: (from, to, where).
    pub news_pop: Option<(i64, i64, Point<Pixels>)>,
    /// Candle multi-charts (plan 11.15): columns and rows; 1×1 is the one chart.
    pub grid: (usize, usize),
    /// Each cell's geometry as painted, for the shared cursor.
    cells: Vec<(
        std::rc::Rc<std::cell::Cell<norsty_ui::charts::CandleGeo>>,
        std::rc::Rc<Vec<crate::data::Bar>>,
    )>,
    _subs: Vec<Subscription>,
}

impl Focusable for Market {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Market {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let hub = hub(cx);
        let p = hub.read(cx).prefs.clone();
        let subs = vec![
            cx.observe(&hub, |_, _, cx| cx.notify()),
            cx.subscribe(&hub, |m: &mut Market, _, e: &HubEvent, cx| match e {
                HubEvent::Symbol => m.on_symbol(cx),
                HubEvent::Change(_) => m.new_mark.fire(norsty_ui::motion::LONG),
                HubEvent::Tick | HubEvent::Prefs | HubEvent::Changes(..) => {}
            }),
        ];
        let px0 = hub.read(cx).world.px(&p.symbol);
        Self {
            hub,
            focus: cx.focus_handle(),
            // Every start opens on days; the choice lasts until the app is closed.
            tf: Tf::D1,
            ext: p.ext,
            copts: CandleOpts { span: 160, ..Default::default() },
            bars: Rc::new(Vec::new()),
            bars_key: (String::new(), Tf::D1, false, u64::MAX),
            geo_c: Rc::default(),
            hover_price: None,
            hover_t: None,
            mouse: Point::default(),
            cv: Viewport::new(160.0, 10.0, 6000.0, 4.0),
            cy: Smooth::default(),
            c_auto: true,
            last_tick: None,
            view_key: (String::new(), Tf::D1, false),
            gesture: None,
            ptr_c: None,
            hl_c: None,
            hits_c: Rc::default(),
            levels_now: Vec::new(),
            cursor: gpui::CursorStyle::Crosshair,
            fit_c: 0.0,
            selection: None,
            selecting: false,
            menu: None,
            _menu_sub: None,
            watch_sort: None,
            new_mark: Pulse::default(),
            px_tween: Tween::new(px0),
            add_input: None,
            add_q: String::new(),
            add_hits: Vec::new(),
            _add_job: None,
            bottom_tab: 0,
            news_pop: None,
            grid: (1, 1),
            cells: Vec::new(),
            _subs: subs,
        }
    }

    pub fn hub<'a>(&self, cx: &'a App) -> &'a Hub {
        self.hub.read(cx)
    }

    fn on_symbol(&mut self, cx: &mut Context<Self>) {
        self.selection = None;
        let px = self.hub(cx).world.px(&self.hub(cx).symbol);
        self.px_tween.jump(px);
        cx.notify();
    }

    /// The bars of the open symbol and frame.
    pub fn bars(&mut self, cx: &App) -> Rc<Vec<Bar>> {
        let h = self.hub.read(cx);
        let key = (h.symbol.clone(), self.tf, self.ext, h.world.bars_rev);
        if key != self.bars_key || self.tf.intraday() {
            self.bars = Rc::new(h.world.bars(&h.symbol, self.tf, self.ext));
            self.bars_key = key;
        }
        self.bars.clone()
    }

    pub fn save_prefs(&self, cx: &mut Context<Self>) {
        let ext = self.ext;
        self.hub.update(cx, |h, _| {
            h.prefs.ext = ext;
            h.save();
        });
    }

    pub fn set_tf(&mut self, tf: Tf, cx: &mut Context<Self>) {
        self.tf = tf;
        self.selection = None;
        self.hub.update(cx, |h, _| h.log_cmd(&format!("timeframe {}", tf.label())));
        cx.notify();
    }

    pub fn step_tf(&mut self, d: isize, cx: &mut Context<Self>) {
        let i = Tf::ALL.iter().position(|x| *x == self.tf).unwrap_or(6) as isize;
        let j = (i + d).clamp(0, Tf::ALL.len() as isize - 1) as usize;
        self.set_tf(Tf::ALL[j], cx);
    }

    pub fn zoom(&mut self, k: f32, cx: &mut Context<Self>) {
        self.key_zoom(f64::from(k));
        cx.notify();
    }

    pub fn pan(&mut self, d: isize, cx: &mut Context<Self>) {
        self.key_pan(-(d.signum() as f64));
        cx.notify();
    }

    pub fn reset_view(&mut self, cx: &mut Context<Self>) {
        self.reset_views();
        self.selection = None;
        cx.notify();
    }

    /// The symbol's menu on a chart (2026-11-30): the company,
    /// its positions, orders and logs, and the watchlist.
    pub fn open_menu(
        &mut self,
        at: Point<Pixels>,
        price: f64,
        tm: i64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let h = self.hub(cx);
        let s = h.symbol.clone();
        let list = h.world.lists.get(h.list).cloned();
        let in_list = list.as_ref().is_some_and(|l| l.symbols.contains(&s) && !l.auto);
        let npos = h.world.positions.iter().filter(|p| p.s == s).count();
        let nord = h
            .world
            .orders
            .iter()
            .filter(|o| o.s == s && o.status == crate::data::OrderStatus::Working)
            .count();
        let mut entries = vec![Entry::Header(
            format!(
                "{s} · {} · {}",
                norsty_ui::format::fmt_px(price),
                if self.tf.intraday() {
                    format!("{} {}", t::day(tm), t::hm(tm))
                } else {
                    t::date(tm)
                }
            )
            .into(),
        )];
        entries.push(Entry::item("company", "About the company…").icon(norsty_ui::Icon::Info));
        entries.push(
            Entry::item("positions", "Positions…")
                .icon(norsty_ui::Icon::Account)
                .kbd(npos.to_string()),
        );
        entries.push(
            Entry::item("orders", "Orders…").icon(norsty_ui::Icon::List).kbd(nord.to_string()),
        );
        entries.push(Entry::item("logs", "Logs…").icon(norsty_ui::Icon::Terminal));
        if in_list {
            entries.push(Entry::Sep);
            entries.push(
                Entry::item(
                    "unwatch",
                    format!("Remove from \"{}\"", list.map(|l| l.name).unwrap_or_default()),
                )
                .danger()
                .kbd("⇧W"),
            );
        }
        let menu = cx.new(|cx| {
            let mut m = Menu::new(entries, cx);
            m.width = 300.0;
            m
        });
        let sub = cx.subscribe_in(&menu, w, move |m: &mut Market, _, e: &MenuEvent, w, cx| {
            let pick = match e {
                MenuEvent::Pick(id) => Some(id.clone()),
                MenuEvent::Close => None,
            };
            m.menu = None;
            m._menu_sub = None;
            if let Some(id) = pick {
                m.menu_pick(&id, w, cx);
            }
            w.focus(&m.focus, cx);
            cx.notify();
        });
        w.focus(&menu.focus_handle(cx), cx);
        self.menu = Some((menu, at, price, tm));
        self._menu_sub = Some(sub);
        cx.notify();
    }

    fn menu_pick(&mut self, id: &SharedString, w: &mut Window, cx: &mut Context<Self>) {
        let s = self.hub(cx).symbol.clone();
        match id.as_ref() {
            "company" => crate::shell::open_company(cx, &s, w),
            "positions" => self.bottom_tab = 0,
            "orders" => self.bottom_tab = 1,
            "logs" => self.bottom_tab = 2,
            "unwatch" => self.hub.update(cx, |h, cx| {
                let i = h.list;
                h.remove_from(&s, i, cx);
            }),
            _ => {}
        }
        cx.notify();
    }
}

impl Render for Market {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timed = norsty_ui::diag::span("explore");
        let watch_on = self.hub(cx).prefs.watch_panel;
        let side_on = self.hub(cx).prefs.strategy_panel;
        div()
            .size_full()
            .flex()
            .gap(px(12.))
            .px(px(12.))
            .pt(px(4.))
            .pb(px(6.))
            .when(watch_on, |d| d.child(self.watch(w, cx)))
            .child(self.center(w, cx))
            .when(side_on, |d| d.child(self.side(cx)))
    }
}

impl Market {
    fn center(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(self.headline(cx))
            .child(if self.grid == (1, 1) { self.quad(w, cx) } else { self.multi(cx) })
            .child(self.book(cx))
            .children(self.news_card(cx))
            .into_any_element()
    }
}
