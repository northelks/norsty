//! Research (the Market until 2026-12-09: the market studied through the agents and with
//! them): watchlists on the left (the realtime top and the rest); the symbol's P&F and the
//! candles it is built from in the middle; under them the paper account's positions,
//! orders and logs; the agents on the right. Every chart action is a command,
//! so the keyboard does it all.

mod agents;
mod book;
mod menus;
mod multi;
mod quad;
mod view;
mod watch;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, Pixels, Point, Render, SharedString,
    Subscription, Window, div, prelude::*, px,
};
use norsty_pnf::{Method, ScaleKind};
use nt_charts::pnf::Built;
use nt_charts::{CandleGeo, CandleOpts, Ease, Level, LevelHit, PnfGeo, PnfOpts, Smooth, Viewport};
use nt_data::{Bar, Tf};
use nt_kit::overlay::{Entry, Menu, MenuEvent};
use nt_kit::theme as t;
use nt_motion::{Pulse, Tween};

use crate::hub::{Hub, HubEvent, hub};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Pnf,
    Both,
    Candles,
    /// The P&F chart as its token string (plan P5, the three views of one chart).
    Tokens,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Mode::Pnf => "pnf",
            Mode::Both => "both",
            Mode::Candles => "candles",
            Mode::Tokens => "tokens",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "pnf" => Mode::Pnf,
            "candles" => Mode::Candles,
            "tokens" => Mode::Tokens,
            _ => Mode::Both,
        }
    }
}

pub fn tf_of(s: &str) -> Tf {
    Tf::parse(s).unwrap_or(Tf::D1)
}

/// What a click on a P&F column shows.
#[derive(Debug, Clone)]
pub struct ColumnInfo {
    pub col: usize,
}

/// Which way up the charts are drawn: the flip (chapter 6) turns them upside down so the
/// user reads the shape without the bias of knowing which way is up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Upright,
    Flipped,
}

/// The trading chart read with its informing charts on one clock (chapter 6).
#[derive(Debug, Clone, Default)]
pub struct Horizons {
    /// Each chart's name and the trend of its standing main line, if one stands.
    pub trends: Vec<(String, Option<norsty_pnf::trendlines::Trend>)>,
    /// Open targets two or more charts agree on: side, mean price, how many charts.
    pub shared: Vec<(norsty_pnf::patterns::Side, f64, usize)>,
}

/// The current column of a chart, as the wire names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    X,
    O,
}

/// The relative-strength chart against the benchmark (chapter 7): the side of its last
/// signal and its current column.
pub type Relative = (Option<norsty_pnf::patterns::Side>, Option<Column>);

/// The benchmark the relative-strength chart divides by.
pub const BENCHMARK: &str = "SPY";

pub struct Market {
    hub: Entity<Hub>,
    pub orientation: Orientation,
    pub focus: FocusHandle,
    pub mode: Mode,
    pub tf: Tf,
    pub ext: bool,
    pub copts: CandleOpts,
    pub popts: PnfOpts,
    // Caches.
    bars: Rc<Vec<Bar>>,
    bars_key: (String, Tf, bool, u64, Orientation),
    built: Rc<RefCell<Option<Built>>>,
    built_key: (usize, i64, PnfOpts, String, Tf),
    /// The agreement map: the newest signal's side at each box × reversal, and its key.
    agreement: Rc<Vec<(f64, i64, Option<bool>)>>,
    agreement_key: (String, Tf, usize, i64),
    /// The informing charts' reading (chapter 6) and its key: each horizon's trend and the
    /// targets two or more charts share.
    horizons: Rc<Horizons>,
    horizons_key: (String, Tf, usize, i64, PnfOpts),
    /// The RS reading of a symbol (`pnf.reading` with the benchmark), the job asking for it
    /// and the symbol and bar count it was last asked for.
    relative: Option<(String, Relative)>,
    relative_job:
        Option<((String, usize), std::sync::mpsc::Receiver<Result<serde_json::Value, String>>)>,
    relative_for: (String, usize),
    pub geo_c: Rc<Cell<CandleGeo>>,
    pub geo_p: Rc<Cell<PnfGeo>>,
    // Pointer state.
    pub hover_price: Option<f64>,
    pub hover_t: Option<i64>,
    pub mouse: Point<Pixels>,
    /// The candles' view, their price range and whether it fits itself.
    pub cv: Viewport,
    pub cy: Smooth,
    pub c_auto: bool,
    /// The P&F view over columns, its middle level and whether it follows the columns.
    pub pv: Viewport,
    pub py: Ease,
    pub p_auto: bool,
    pub last_tick: Option<Instant>,
    view_key: (String, Tf, bool),
    pview_key: (u64, i64, Method, ScaleKind, bool),
    pub gesture: Option<view::Gesture>,
    pub ptr_c: Option<(f32, f32)>,
    pub ptr_p: Option<(f32, f32)>,
    pub hl_c: Option<usize>,
    pub hl_p: Option<usize>,
    pub hits_c: Rc<RefCell<Vec<LevelHit>>>,
    pub hits_p: Rc<RefCell<Vec<LevelHit>>>,
    pub levels_now: Vec<Level>,
    pub cols_sel: Option<(usize, usize)>,
    pub cursor: gpui::CursorStyle,
    /// The sizes the views were last fitted to.
    pub fit_c: f32,
    pub fit_p: (f32, f32),
    pub selection: Option<(usize, usize)>,
    pub selecting: bool,
    pub picked_col: Option<usize>,
    pub column: Option<ColumnInfo>,
    pub menu: Option<(Entity<Menu>, Point<Pixels>, f64, i64)>,
    _menu_sub: Option<Subscription>,
    pub watch_sort: Option<(usize, bool)>,
    /// Morph between candles and P&F: running from `morph_from` mode.
    pub morph: Option<(Instant, bool)>,
    pub new_mark: Pulse,
    pub px_tween: Tween,
    add_input: Option<(Entity<nt_kit::input::TextInput>, Subscription)>,
    /// The add field's search: the query asked, its hits (ticker, name) and the job.
    add_q: String,
    add_hits: Vec<(String, String)>,
    _add_job: Option<gpui::Task<()>>,
    /// The tab under the chart: positions, orders, logs, agents.
    pub bottom_tab: usize,
    /// The news of a mark under the bars: (from, to, where).
    pub news_pop: Option<(i64, i64, Point<Pixels>)>,
    /// Candle multi-charts (plan 11.15): columns and rows; 1×1 is the one chart.
    pub grid: (usize, usize),
    /// Each cell's geometry as painted, for the shared cursor.
    cells:
        Vec<(std::rc::Rc<std::cell::Cell<nt_charts::CandleGeo>>, std::rc::Rc<Vec<nt_data::Bar>>)>,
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
                HubEvent::Change(_) => m.new_mark.fire(nt_motion::LONG),
                HubEvent::Tick | HubEvent::Prefs | HubEvent::Changes(..) => {}
            }),
        ];
        let px0 = hub.read(cx).world.px(&p.symbol);
        Self {
            hub,
            orientation: Orientation::Upright,
            focus: cx.focus_handle(),
            mode: Mode::parse(&p.chart_mode),
            tf: tf_of(&p.tf),
            ext: p.ext,
            copts: CandleOpts { span: 160, ..Default::default() },
            popts: PnfOpts {
                box_size: p.pnf_box,
                auto_box: p.pnf_auto,
                reversal: p.pnf_reversal,
                method: Method::parse(&p.pnf_method).unwrap_or(Method::HighLow),
                scale: if p.pnf_points { ScaleKind::Fixed } else { ScaleKind::Pct },
                // Signals, the 45-degree lines and the counts' bands; the SIGNALS chip hides them.
                analysis: true,
                ..Default::default()
            },
            bars: Rc::new(Vec::new()),
            bars_key: (String::new(), Tf::D1, false, u64::MAX, Orientation::Upright),
            built: Rc::new(RefCell::new(None)),
            built_key: (usize::MAX, 0, PnfOpts::default(), String::new(), Tf::D1),
            agreement: Rc::default(),
            agreement_key: (String::new(), Tf::D1, 0, 0),
            horizons: Rc::default(),
            horizons_key: (String::new(), Tf::D1, 0, 0, PnfOpts::default()),
            relative: None,
            relative_job: None,
            relative_for: (String::new(), 0),
            geo_c: Rc::default(),
            geo_p: Rc::default(),
            hover_price: None,
            hover_t: None,
            mouse: Point::default(),
            cv: Viewport::new(160.0, 10.0, 6000.0, 4.0),
            cy: Smooth::default(),
            c_auto: true,
            pv: Viewport::new(60.0, 6.0, 4000.0, 2.0),
            py: Ease::default(),
            p_auto: true,
            last_tick: None,
            view_key: (String::new(), Tf::D1, false),
            pview_key: (0, 0, Method::HighLow, ScaleKind::Pct, false),
            gesture: None,
            ptr_c: None,
            ptr_p: None,
            hl_c: None,
            hl_p: None,
            hits_c: Rc::default(),
            hits_p: Rc::default(),
            levels_now: Vec::new(),
            cols_sel: None,
            cursor: gpui::CursorStyle::Crosshair,
            fit_c: 0.0,
            fit_p: (0.0, 0.0),
            selection: None,
            selecting: false,
            picked_col: None,
            column: None,
            menu: None,
            _menu_sub: None,
            watch_sort: None,
            morph: None,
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
        self.cols_sel = None;
        self.selection = None;
        self.picked_col = None;
        self.column = None;
        self.popts.shift = 0;
        let px = self.hub(cx).world.px(&self.hub(cx).symbol);
        self.px_tween.jump(px);
        cx.notify();
    }

    /// The bars of the open symbol and frame.
    pub fn bars(&mut self, cx: &App) -> Rc<Vec<Bar>> {
        let h = self.hub.read(cx);
        let key = (h.symbol.clone(), self.tf, self.ext, h.world.bars_rev, self.orientation);
        if key != self.bars_key || self.tf.intraday() {
            let bars = h.world.bars(&h.symbol, self.tf, self.ext);
            self.bars = Rc::new(match self.orientation {
                Orientation::Upright => bars,
                Orientation::Flipped => nt_charts::pnf::flipped(&bars, self.popts.scale),
            });
            self.bars_key = key;
        }
        self.bars.clone()
    }

    pub fn built(&mut self, cx: &App) -> Rc<RefCell<Option<Built>>> {
        let bars = self.bars(cx);
        let h = self.hub.read(cx);
        let last_t = bars.last().map_or(0, |b| b.t);
        let key = (bars.len(), last_t, self.popts.clone(), h.symbol.clone(), self.tf);
        // Rebuild when the input changes; the forming bar changes every tick, so a cheap
        // rebuild for the last bar is fine (norsty_pnf builds 10 000 bars in well under 1 ms).
        let last_c = bars.last().map_or(0.0, |b| b.c);
        let need = key != self.built_key
            || self.built.borrow().as_ref().is_none_or(|b| {
                b.chart.columns.last().is_none_or(|c| {
                    (b.chart.scale.level(last_c) as i64) > c.hi
                        || (b.chart.scale.level(last_c) as i64) < c.lo
                })
            });
        if need {
            *self.built.borrow_mut() = nt_charts::pnf::build(&bars, &self.popts);
            self.built_key = key;
        }
        self.built.clone()
    }

    pub fn save_prefs(&self, cx: &mut Context<Self>) {
        let (mode, tf, ext, po) = (
            self.mode.key().to_string(),
            self.tf.label().to_string(),
            self.ext,
            self.popts.clone(),
        );
        self.hub.update(cx, |h, _| {
            let p = &mut h.prefs;
            p.chart_mode = mode;
            p.tf = tf;
            p.ext = ext;
            p.pnf_box = po.box_size;
            p.pnf_auto = po.auto_box;
            p.pnf_reversal = po.reversal;
            p.pnf_method = po.method.as_str().into();
            p.pnf_points = po.scale == ScaleKind::Fixed;
            h.save();
        });
    }

    pub fn set_mode(&mut self, m: Mode, cx: &mut Context<Self>) {
        if m == self.mode {
            return;
        }
        // Morph when switching between the single charts.
        if (self.mode == Mode::Candles && m == Mode::Pnf)
            || (self.mode == Mode::Pnf && m == Mode::Candles)
        {
            if nt_motion::animates(cx) {
                self.morph = Some((Instant::now(), m == Mode::Pnf));
            }
        }
        self.mode = m;
        self.hub.update(cx, |h, _| h.log_cmd(&format!("chart {}", m.key())));
        self.save_prefs(cx);
        cx.notify();
    }

    pub fn set_tf(&mut self, tf: Tf, cx: &mut Context<Self>) {
        self.tf = tf;
        self.selection = None;
        self.cols_sel = None;
        self.picked_col = None;
        self.popts.shift = 0;
        self.hub.update(cx, |h, _| h.log_cmd(&format!("timeframe {}", tf.label())));
        self.save_prefs(cx);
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
        self.cols_sel = None;
        self.picked_col = None;
        self.column = None;
        cx.notify();
    }

    /// The symbol's menu on a chart (2026-11-30): the company, the agents on the symbol,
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
            .filter(|o| o.s == s && o.status == nt_data::OrderStatus::Working)
            .count();
        let nagents = h.agents.iter().filter(|a| a.universe.contains(&s)).count();
        let mut entries = vec![Entry::Header(
            format!(
                "{s} · {} · {}",
                nt_charts::fmt_px(price),
                if self.tf.intraday() {
                    format!("{} {}", t::day(tm), t::hm(tm))
                } else {
                    t::date(tm)
                }
            )
            .into(),
        )];
        entries.push(Entry::item("company", "About the company…").icon(nt_kit::Icon::Info));
        entries.push(
            Entry::item("agents", format!("Agents on {s}…"))
                .icon(nt_kit::Icon::Agent)
                .kbd(nagents.to_string()),
        );
        entries.push(
            Entry::item("positions", "Positions…")
                .icon(nt_kit::Icon::Account)
                .kbd(npos.to_string()),
        );
        entries
            .push(Entry::item("orders", "Orders…").icon(nt_kit::Icon::List).kbd(nord.to_string()));
        entries.push(Entry::item("logs", "Logs…").icon(nt_kit::Icon::Terminal));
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
            "agents" => {
                self.bottom_tab = 3;
                crate::shell::open_agents_on(cx, &s, w);
            }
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
        let _timed = nt_kit::diag::span("explore");
        let watch_on = self.hub(cx).prefs.watch_panel;
        let agents_on = self.hub(cx).prefs.agents_panel;
        div()
            .size_full()
            .flex()
            .gap(px(12.))
            .px(px(12.))
            .pt(px(4.))
            .pb(px(6.))
            .when(watch_on, |d| d.child(self.watch(w, cx)))
            .child(self.center(w, cx))
            .when(agents_on, |d| d.child(self.agents_side(cx)))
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
