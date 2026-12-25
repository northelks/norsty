//! The app's shared state: the live world (Alpaca through `norsty serve`'s feed and the local
//! store), the settings, the open symbol and list, the transcript, the agents and the
//! strategy list. One entity; every view reads it and observes it. It drains the feed
//! and the workers once a second (the feed's trades every 250 ms).

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use crate::data::{Change, WatchList, World};
use gpui::{App, AppContext, Context, Entity, EventEmitter, Global, Task};
use norsty_proto::agents::{Agent, Results, Roster};
use norsty_proto::data::{Assets, Bars, News, Refresh, Status};
use norsty_proto::methods::{
    AgentsResults, AgentsRoster, DataAssets, DataBars, DataNews, DataStatus,
    PaperStatus as PaperView,
};
use norsty_proto::paper::PaperStatus;
use norsty_proto::params::{self, Nothing};
use norsty_ui::theme::{self as t, FontScale};

use crate::feed::{Answer, Feed};
use crate::prefs::Prefs;

/// The free plan streams at most 30 symbols: the top of a watchlist.
pub const MAX_REALTIME: usize = 30;

/// The automatic lists the feed fills (2026-11-30).
pub const AUTO_LISTS: [(&str, &str); 3] = [
    ("Day gainers", "the day's biggest gainers (Alpaca's movers)"),
    ("15m gainers", "the biggest gainers of the last 15 minutes among the day's movers"),
    ("Volume leaders", "the most traded by volume today"),
];

/// Questions about symbols on their way: each symbol with its answer to come.
type Jobs<T> = Vec<(String, Receiver<Answer<T>>)>;

/// Takes the jobs that were answered out of `jobs`.
fn answered<T>(jobs: &mut Jobs<T>) -> Vec<(String, Answer<T>)> {
    let mut came = Vec::new();
    jobs.retain(|(symbol, rx)| match rx.try_recv() {
        Ok(answer) => {
            came.push((symbol.clone(), answer));
            false
        }
        Err(TryRecvError::Empty) => true,
        Err(TryRecvError::Disconnected) => {
            came.push((symbol.clone(), Err("no answer came".to_owned())));
            false
        }
    });
    came
}

/// The answer on `waiting`, once it came. What the core could not answer is `None`: the
/// screen keeps the last, and the core's state is shown elsewhere.
fn landed<T>(waiting: &mut Option<Receiver<Answer<T>>>) -> Option<T> {
    let answer = match waiting.as_ref()?.try_recv() {
        Ok(answer) => answer.ok(),
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => None,
    };
    *waiting = None;
    answer
}

pub struct Hub {
    pub world: World,
    pub prefs: Prefs,
    pub symbol: String,
    pub list: usize,
    /// The strategy and the agent open in their sections.
    pub strategy: String,
    pub agent: String,
    /// The desk as commands: every command run, in order (for the transcript).
    pub transcript: Vec<(i64, String)>,
    /// The live link: the feed of the market's `norsty serve`.
    pub feed: Option<Feed>,
    /// The account's first positions and orders reports came (the book at start).
    positions_seen: bool,
    orders_seen: bool,
    rt_sent: Vec<String>,
    snap_at: i64,
    movers_at: i64,
    feed_restarts: u32,
    /// Bars asked from the store, by symbol.
    bars_jobs: Jobs<Bars>,
    pub loading: HashSet<String>,
    /// Symbols whose bars came this session.
    loaded: HashSet<String>,
    /// What the chart grid asked for: once a ticker, so a failed one is not asked every frame.
    grid_asked: HashSet<String>,
    /// Company names asked from Alpaca's asset list, by symbol.
    name_jobs: Jobs<Assets>,
    /// News asked from the store (`data.news`), by symbol.
    news_jobs: Jobs<News>,
    /// The account's status (`data.status`), or why it could not be asked.
    pub alpaca: Option<Result<Status, String>>,
    alpaca_rx: Option<Receiver<Answer<Status>>>,
    /// The agents with their state on the host, read every few seconds.
    pub agents: Vec<Agent>,
    agents_rx: Option<Receiver<Answer<Roster>>>,
    agents_at: i64,
    /// Paper trading and the agents' results, read every quarter minute.
    pub views: Views,
    paper_rx: Option<Receiver<Answer<PaperStatus>>>,
    results_rx: Option<Receiver<Answer<Results>>>,
    views_at: i64,
    _tick: Task<()>,
}

mod lists;
mod live;
mod views;

pub use views::Views;
mod store;

pub use lists::is_ticker;
use lists::{CORE, lists_of};
pub(crate) use store::*;

#[derive(Debug, Clone)]
pub enum HubEvent {
    Tick,
    Symbol,
    Prefs,
    /// The paper account changed: an order made, filled or cancelled, a position opened or
    /// closed.
    Change(Change),
    /// Many changes at once, told as one: a title and a line.
    Changes(String, String),
}

/// More changes than this in one report are told as one notice.
const MANY_CHANGES: usize = 3;

impl EventEmitter<HubEvent> for Hub {}

struct HubGlobal(Entity<Hub>);
impl Global for HubGlobal {}

pub fn hub(cx: &App) -> Entity<Hub> {
    cx.global::<HubGlobal>().0.clone()
}

pub fn init(cx: &mut App, prefs: Prefs) -> Entity<Hub> {
    let e = cx.new(|cx| Hub::new(prefs, cx));
    cx.set_global(HubGlobal(e.clone()));
    e
}

impl Hub {
    fn new(prefs: Prefs, cx: &mut Context<Self>) -> Self {
        set_own_alpaca(prefs.own_alpaca);
        let mut world = World::live();
        world.lists = lists_of(&prefs);
        for l in &world.lists.clone() {
            for s in &l.symbols {
                world.ensure_symbol(s, "");
            }
        }
        apply_look(&prefs);
        let tick = cx.spawn(async move |this, cx| {
            let mut n = 0u64;
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                n += 1;
                if this.update(cx, |h, cx| h.tick(n.is_multiple_of(4), cx)).is_err() {
                    break;
                }
            }
        });
        let symbol =
            if prefs.symbol.is_empty() { CORE[0].to_string() } else { prefs.symbol.clone() };
        world.ensure_symbol(&symbol, "");
        let list = prefs.list.min(world.lists.len().saturating_sub(1));
        let mut h = Self {
            world,
            prefs,
            symbol,
            list,
            strategy: "momentum".to_owned(),
            agent: "study".to_owned(),
            transcript: Vec::new(),
            feed: None,
            positions_seen: false,
            orders_seen: false,
            rt_sent: Vec::new(),
            snap_at: 0,
            movers_at: 0,
            feed_restarts: 0,
            bars_jobs: Vec::new(),
            loading: HashSet::new(),
            loaded: HashSet::new(),
            grid_asked: HashSet::new(),
            news_jobs: Vec::new(),
            name_jobs: Vec::new(),
            alpaca: None,
            alpaca_rx: None,
            agents: Vec::new(),
            agents_rx: None,
            views: Views::default(),
            paper_rx: None,
            results_rx: None,
            views_at: 0,
            agents_at: 0,
            _tick: tick,
        };
        h.connect();
        let sym = h.symbol.clone();
        h.load_bars(&sym, true);
        h.load_news(&sym);
        h.load_name(&sym);
        h
    }

    /// The company's name when it is not known yet.
    pub fn load_name(&mut self, s: &str) {
        if self.world.symbol(s).is_some_and(|x| !x.name.is_empty())
            || self.name_jobs.iter().any(|(x, _)| x == s)
        {
            return;
        }
        self.name_jobs.push((
            s.to_string(),
            crate::feed::call::<DataAssets>(&params::Assets {
                query: s.to_string(),
                limit: Some(1),
            }),
        ));
    }

    /// The symbol's news (the last two weeks fetched when this month's file is old).
    pub fn load_news(&mut self, s: &str) {
        if self.news_jobs.iter().any(|(x, _)| x == s) {
            return;
        }
        self.news_jobs.push((
            s.to_string(),
            crate::feed::call::<DataNews>(&params::Stored {
                symbol: s.to_string(),
                limit: Some(300),
                refresh: false,
            }),
        ));
    }

    /// Reads the agents again at the next second (after a file changed).
    pub fn refresh_agents(&mut self) {
        self.agents_at = 0;
    }

    /// The store's bars of `s`; with `refresh` brought up to now first (at most the last
    /// month of minutes): a ticker that is not on the stream, or the first time.
    pub fn load_bars(&mut self, s: &str, refresh: bool) {
        if self.loading.contains(s) {
            return;
        }
        self.loading.insert(s.to_string());
        self.bars_jobs.push((
            s.to_string(),
            crate::feed::call::<DataBars>(&params::Stored {
                symbol: s.to_string(),
                limit: None,
                refresh,
            }),
        ));
    }

    /// Loads the bars of the chart grid's tickers that were never opened.
    pub fn load_grid(&mut self, symbols: &[String]) {
        for s in symbols {
            if !self.loaded.contains(s) && self.grid_asked.insert(s.clone()) {
                self.load_bars(s, true);
            }
        }
    }

    fn tick(&mut self, second: bool, cx: &mut Context<Self>) {
        if let Some(f) = &self.feed {
            for event in f.drain() {
                self.on_feed(event, cx);
            }
        }
        if !second {
            cx.notify();
            return;
        }
        if self.feed.as_ref().is_some_and(|f| !f.alive()) && self.feed_restarts < 5 {
            self.feed_restarts += 1;
            self.feed = Feed::start();
            self.rt_sent.clear();
        }
        self.sync_feed();
        if let Some(rx) = &self.alpaca_rx
            && let Ok(r) = rx.try_recv()
        {
            self.alpaca = Some(r);
            self.alpaca_rx = None;
        }
        let now = crate::data::now();
        if self.agents_rx.is_none() && now - self.agents_at >= 3 {
            self.agents_rx = Some(crate::feed::call::<AgentsRoster>(&Nothing {}));
            self.agents_at = now;
        }
        if let Some(roster) = landed(&mut self.agents_rx) {
            self.agents = roster.agents;
        }
        if self.paper_rx.is_none() && self.results_rx.is_none() && now - self.views_at >= 15 {
            self.views_at = now;
            self.paper_rx = Some(crate::feed::call::<PaperView>(&Nothing {}));
            self.results_rx = Some(crate::feed::call::<AgentsResults>(&Nothing {}));
        }
        if let Some(paper) = landed(&mut self.paper_rx) {
            self.views.paper = Some(paper);
        }
        if let Some(results) = landed(&mut self.results_rx) {
            self.views.results = results.results;
        }
        for (s, answer) in answered(&mut self.bars_jobs) {
            self.loading.remove(&s);
            match answer {
                Ok(v) => {
                    self.world.put_bars(
                        &s,
                        crate::feed::bars_of(&v.daily),
                        crate::feed::bars_of(&v.minutes),
                    );
                    self.loaded.insert(s.clone());
                    if let Some(Refresh::Failed { error: e }) = &v.refresh {
                        self.log_line(
                            crate::data::Level::Warn,
                            &format!("{s}: the update did not come: {e}"),
                        );
                    }
                }
                Err(e) => self.log_line(crate::data::Level::Warn, &format!("{s}: bars: {e}")),
            }
        }
        for (s, answer) in answered(&mut self.name_jobs) {
            if let Ok(assets) = answer
                && let Some(n) =
                    assets.items.iter().find(|x| x.symbol == s).and_then(|x| x.name.as_deref())
            {
                self.world.ensure_symbol(&s, n);
            }
        }
        for (s, answer) in answered(&mut self.news_jobs) {
            match answer {
                Ok(v) => {
                    let items: Vec<crate::data::News> = v
                        .items
                        .into_iter()
                        .map(|n| crate::data::News {
                            id: n.id.and_then(|id| u64::try_from(id).ok()).unwrap_or(0),
                            t: n.time,
                            symbols: n.symbols.unwrap_or_default(),
                            source: n.source.unwrap_or_default(),
                            headline: n.headline.unwrap_or_default(),
                            body: n.summary.unwrap_or_default(),
                            sentiment: 0.0,
                            kind: "news".into(),
                            url: n.url.unwrap_or_default(),
                        })
                        .collect();
                    let ids: HashSet<u64> = items.iter().map(|n| n.id).collect();
                    self.world.news.retain(|n| !ids.contains(&n.id));
                    self.world.news.extend(items);
                    self.world.news.sort_by_key(|n| std::cmp::Reverse(n.t));
                    self.world.bars_rev += 1;
                }
                Err(e) => self.log_line(crate::data::Level::Warn, &format!("{s}: news: {e}")),
            }
        }
        cx.emit(HubEvent::Tick);
        cx.notify();
    }

    fn log_line(&mut self, level: crate::data::Level, text: &str) {
        self.world.logs.push(crate::data::LogLine {
            t: crate::data::now(),
            level,
            target: "terminal".into(),
            job: String::new(),
            text: text.into(),
        });
        if self.world.logs.len() > 5000 {
            self.world.logs.drain(..1000);
        }
    }

    pub fn set_symbol(&mut self, s: &str, cx: &mut Context<Self>) {
        let s = s.trim().to_uppercase();
        if s.is_empty() || self.symbol == s {
            return;
        }
        self.world.ensure_symbol(&s, "");
        self.symbol = s.clone();
        self.prefs.symbol = s.clone();
        self.log_cmd(&format!("symbol {s}"));
        // Not on the stream (or not loaded yet): up to now from the store and Alpaca.
        let refresh = !self.is_realtime(&s) || !self.loaded.contains(&s);
        if refresh || !self.world.has_bars(&s) {
            self.load_bars(&s, true);
        }
        if let Some(f) = &self.feed
            && !self.world.realtime.contains(&s)
        {
            f.snapshots(std::slice::from_ref(&s));
        }
        self.load_news(&s);
        self.load_name(&s);
        cx.emit(HubEvent::Symbol);
        self.save();
        cx.notify();
    }

    pub fn log_cmd(&mut self, s: &str) {
        self.transcript.push((crate::data::now(), s.to_string()));
        if self.transcript.len() > 2000 {
            self.transcript.remove(0);
        }
    }

    pub fn save(&self) {
        self.prefs.save();
    }

    pub fn prefs_changed(&mut self, cx: &mut Context<Self>) {
        apply_look(&self.prefs);
        self.save();
        cx.emit(HubEvent::Prefs);
        cx.notify();
    }
}

/// A change as (kind, title, body, symbol) for the bell and the pop-up.
pub fn change_text(c: &Change) -> (crate::data::NoteKind, String, String, String) {
    use crate::data::NoteKind;
    let px = |x: f64| norsty_ui::format::fmt_px(x);
    match c {
        Change::OrderNew(o) => (
            NoteKind::System,
            format!("Order · {} {} {} {}", o.s, o.side.label(), o.qty, o.kind.label()),
            format!(
                "{}{}",
                if o.px > 0.0 { format!("@ {} · ", px(o.px)) } else { String::new() },
                o.by
            ),
            o.s.clone(),
        ),
        Change::OrderFilled(o) => (
            NoteKind::Fill,
            format!("Filled · {} {} {}", o.s, o.side.label(), o.qty),
            format!("@ {} · {}", px(o.fill_px.unwrap_or(o.px)), o.by),
            o.s.clone(),
        ),
        Change::OrderCancelled(o) => (
            NoteKind::System,
            format!("Cancelled · {} {} {}", o.s, o.side.label(), o.qty),
            o.by.clone(),
            o.s.clone(),
        ),
        Change::PositionOpened(p) => (
            NoteKind::Fill,
            format!(
                "Position opened · {} {}{}",
                p.s,
                if p.qty < 0 { "short " } else { "" },
                p.qty.abs()
            ),
            format!("@ {}", px(p.avg)),
            p.s.clone(),
        ),
        Change::PositionClosed(p) => (
            NoteKind::Fill,
            format!("Position closed · {}", p.s),
            format!("{} shares from {}", p.qty.abs(), px(p.avg)),
            p.s.clone(),
        ),
    }
}

pub fn apply_look(p: &Prefs) {
    t::set_scale(
        FontScale::ALL.into_iter().find(|f| f.label() == p.font_scale).unwrap_or_default(),
    );
    t::set_colorblind(p.colorblind);
    t::set_dense(p.dense);
}

/// Motion follows the setting (applied by the shell, which has the App).
pub fn apply_motion(p: &Prefs, cx: &mut App) {
    norsty_ui::motion::set(cx, norsty_ui::motion::Motion::parse(&p.motion));
}
