//! The app's shared state: the live world (Alpaca through `norsty serve`'s feed and the local
//! store), the settings, the open symbol and list, the transcript, the agents and the
//! strategy list. One entity; every view reads it and observes it. It drains the feed
//! and the workers once a second (the feed's trades every 250 ms).

use std::collections::HashSet;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use gpui::{App, AppContext, Context, Entity, EventEmitter, Global, Task};
use nt_data::proto::agents::{Log, LogRow, Roster};
use nt_data::proto::data::{Assets, Bars, News, Refresh, Status};
use nt_data::{Change, TickOut, WatchList, World};
use nt_kit::theme::{self as t, FontScale};
use serde_json::{Value, json};

use crate::feed::Feed;
use crate::prefs::Prefs;

/// The free plan streams at most 30 symbols: the top of a watchlist.
pub const MAX_REALTIME: usize = 30;

/// The automatic lists the feed fills (2026-11-30).
pub const AUTO_LISTS: [(&str, &str); 3] = [
    ("Day gainers", "the day's biggest gainers (Alpaca's movers)"),
    ("15m gainers", "the biggest gainers of the last 15 minutes among the day's movers"),
    ("Volume leaders", "the most traded by volume today"),
];

/// One agent kind with what it did and its state on the host (`norsty data agents`).
pub type AgentInfo = nt_data::proto::agents::Agent;

pub struct Hub {
    pub world: World,
    pub prefs: Prefs,
    pub symbol: String,
    pub list: usize,
    /// The desk as commands: every command run, in order (for the transcript).
    pub transcript: Vec<(i64, String)>,
    pub last_tick: TickOut,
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
    bars_jobs: Vec<(String, Receiver<Result<Value, String>>)>,
    /// Agents being started or stopped: the name and the answer.
    state_jobs: Vec<(String, Receiver<Result<Value, String>>)>,
    pub loading: HashSet<String>,
    /// Symbols whose bars came this session.
    loaded: HashSet<String>,
    /// Company names asked from Alpaca's asset list, by symbol.
    name_jobs: Vec<(String, Receiver<Result<Value, String>>)>,
    /// News asked from the store (`norsty data news`), by symbol.
    news_jobs: Vec<(String, Receiver<Result<Value, String>>)>,
    /// `norsty data status`: the keys and the paper account.
    /// The account's status (`data.status`), or why it could not be asked.
    pub alpaca: Option<Result<Status, String>>,
    alpaca_rx: Option<Receiver<Result<Value, String>>>,
    /// The agents of `agents/` and their state.
    pub agents: Vec<AgentInfo>,
    /// The agent runtime as `norsty data agents` sees it: the running host's process table
    /// (with quotas and memory) and the journal's last runs; read every few seconds.
    pub runtime: Option<Roster>,
    agents_rx: Option<Receiver<Result<Value, String>>>,
    agents_at: i64,
    /// The agents' log, newest first (`norsty data log`), read every few seconds.
    pub agent_log: Vec<LogRow>,
    log_rx: Option<Receiver<Result<Value, String>>>,
    log_at: i64,
    /// The agents' side read every quarter minute: `programs`, `autonomy` and `theses`.
    pub views: Views,
    views_rx: Vec<(ViewKind, Receiver<Result<Value, String>>)>,
    views_at: i64,
    _tick: Task<()>,
}

mod lists;
mod live;
mod views;

pub use views::{ViewKind, Views};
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
            transcript: Vec::new(),
            last_tick: TickOut::default(),
            feed: None,
            positions_seen: false,
            orders_seen: false,
            rt_sent: Vec::new(),
            snap_at: 0,
            movers_at: 0,
            feed_restarts: 0,
            bars_jobs: Vec::new(),
            state_jobs: Vec::new(),
            loading: HashSet::new(),
            loaded: HashSet::new(),
            news_jobs: Vec::new(),
            name_jobs: Vec::new(),
            alpaca: None,
            alpaca_rx: None,
            agents: Vec::new(),
            runtime: None,
            agents_rx: None,
            agent_log: Vec::new(),
            log_rx: None,
            log_at: 0,
            views: Views::default(),
            views_rx: Vec::new(),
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
        self.name_jobs.push((s.to_string(), crate::feed::data_of(&["assets", s, "--limit", "1"])));
    }

    /// The symbol's news (the last two weeks fetched when this month's file is old).
    pub fn load_news(&mut self, s: &str) {
        if self.news_jobs.iter().any(|(x, _)| x == s) {
            return;
        }
        self.news_jobs.push((s.to_string(), crate::feed::data_of(&["news", s, "--limit", "300"])));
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
        let mut args = vec!["bars".to_string(), s.to_string()];
        if refresh {
            args.push("--refresh".into());
        }
        self.loading.insert(s.to_string());
        self.bars_jobs.push((s.to_string(), crate::feed::data(args)));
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
        if self.feed.as_mut().is_some_and(|f| !f.alive()) && self.feed_restarts < 5 {
            self.feed_restarts += 1;
            self.feed = Feed::start();
            self.rt_sent.clear();
        }
        self.sync_feed();
        if let Some(rx) = &self.alpaca_rx
            && let Ok(r) = rx.try_recv()
        {
            self.alpaca = Some(r.and_then(|value| {
                serde_json::from_value::<Status>(value)
                    .map_err(|error| format!("a status that does not read: {error}"))
            }));
            self.alpaca_rx = None;
        }
        let now = nt_data::now();
        if self.agents_rx.is_none() && now - self.agents_at >= 3 {
            self.agents_rx = Some(crate::feed::data_of(&["agents"]));
            self.agents_at = now;
        }
        if let Some(rx) = &self.agents_rx
            && let Ok(r) = rx.try_recv()
        {
            if let Ok(value) = r {
                match serde_json::from_value::<Roster>(value) {
                    Ok(roster) => {
                        self.agents.clone_from(&roster.agents);
                        self.runtime = Some(roster);
                    }
                    Err(error) => {
                        eprintln!("norsty-terminal: a roster that does not read: {error}")
                    }
                }
            }
            self.agents_rx = None;
        }
        if self.log_rx.is_none() && now - self.log_at >= 5 {
            self.log_rx = Some(crate::feed::data_of(&["log", "--limit", "120"]));
            self.log_at = now;
        }
        if let Some(rx) = &self.log_rx
            && let Ok(r) = rx.try_recv()
        {
            if let Ok(v) = r {
                match serde_json::from_value::<Log>(v) {
                    Ok(log) => self.agent_log = log.rows,
                    Err(error) => eprintln!("norsty-terminal: a log that does not read: {error}"),
                }
            }
            self.log_rx = None;
        }
        if self.views_rx.is_empty() && now - self.views_at >= 15 {
            self.views_at = now;
            for kind in ViewKind::ALL {
                self.views_rx.push((kind, crate::feed::data_of(&[kind.command()])));
            }
        }
        let mut came = Vec::new();
        self.views_rx.retain(|(k, rx)| match rx.try_recv() {
            Ok(r) => {
                came.push((*k, r));
                false
            }
            Err(_) => true,
        });
        // A server that cannot answer is shown elsewhere; an answer that does not read is
        // a defect of the wire and goes to stderr.
        for (kind, answer) in came {
            if let Ok(value) = answer
                && let Err(error) = self.views.take(kind, value)
            {
                eprintln!("norsty-terminal: a view that does not read: {error}");
            }
        }
        let mut states = Vec::new();
        self.state_jobs.retain(|(n, rx)| match rx.try_recv() {
            Ok(r) => {
                states.push((n.clone(), r));
                false
            }
            Err(_) => true,
        });
        for (n, r) in states {
            if let Err(e) = r {
                self.log_line(nt_data::Level::Warn, &format!("{n}: the state did not change: {e}"));
            }
            self.refresh_agents();
        }
        let mut got = Vec::new();
        self.bars_jobs.retain(|(s, rx)| match rx.try_recv() {
            Ok(r) => {
                got.push((s.clone(), r));
                false
            }
            Err(_) => true,
        });
        for (s, r) in got {
            self.loading.remove(&s);
            let read = r.and_then(|v| {
                serde_json::from_value::<Bars>(v).map_err(|e| format!("they do not read: {e}"))
            });
            match read {
                Ok(v) => {
                    self.world.put_bars(
                        &s,
                        crate::feed::bars_of(&v.daily),
                        crate::feed::bars_of(&v.minutes),
                    );
                    self.loaded.insert(s.clone());
                    if let Some(Refresh::Failed { error: e }) = &v.refresh {
                        self.log_line(
                            nt_data::Level::Warn,
                            &format!("{s}: the update did not come: {e}"),
                        );
                    }
                }
                Err(e) => self.log_line(nt_data::Level::Warn, &format!("{s}: bars: {e}")),
            }
        }
        let mut names = Vec::new();
        self.name_jobs.retain(|(s, rx)| match rx.try_recv() {
            Ok(r) => {
                names.push((s.clone(), r));
                false
            }
            Err(_) => true,
        });
        for (s, r) in names {
            if let Ok(v) = r
                && let Ok(assets) = serde_json::from_value::<Assets>(v)
                && let Some(n) =
                    assets.items.iter().find(|x| x.symbol == s).and_then(|x| x.name.as_deref())
            {
                self.world.ensure_symbol(&s, n);
            }
        }
        let mut got = Vec::new();
        self.news_jobs.retain(|(s, rx)| match rx.try_recv() {
            Ok(r) => {
                got.push((s.clone(), r));
                false
            }
            Err(_) => true,
        });
        for (s, r) in got {
            let read = r.and_then(|v| {
                serde_json::from_value::<News>(v).map_err(|e| format!("it does not read: {e}"))
            });
            match read {
                Ok(v) => {
                    let items: Vec<nt_data::News> = v
                        .items
                        .into_iter()
                        .map(|n| nt_data::News {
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
                Err(e) => self.log_line(nt_data::Level::Warn, &format!("{s}: news: {e}")),
            }
        }
        let out = self.world.tick();
        self.last_tick = out;
        cx.emit(HubEvent::Tick);
        cx.notify();
    }

    fn log_line(&mut self, level: nt_data::Level, text: &str) {
        self.world.logs.push(nt_data::LogLine {
            t: nt_data::now(),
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
        if let Some(f) = self.feed.as_mut()
            && !self.world.realtime.contains(&s)
        {
            f.send(&json!({"snapshots": [s]}));
        }
        self.load_news(&s);
        self.load_name(&s);
        cx.emit(HubEvent::Symbol);
        self.save();
        cx.notify();
    }

    pub fn log_cmd(&mut self, s: &str) {
        self.transcript.push((nt_data::now(), s.to_string()));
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
pub fn change_text(c: &Change) -> (nt_data::NoteKind, String, String, String) {
    use nt_data::NoteKind;
    let px = |x: f64| nt_charts::fmt_px(x);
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
    nt_kit::editor::set(nt_kit::editor::Editor::parse(&p.editor));
}

/// Motion follows the setting (applied by the shell, which has the App).
pub fn apply_motion(p: &Prefs, cx: &mut App) {
    nt_motion::set(cx, nt_motion::Motion::parse(&p.motion));
}
