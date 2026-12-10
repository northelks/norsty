//! The app's shared state: the live world (Alpaca through `norsty feed` and the local
//! store), the settings, the open symbol and list, the transcript, the agents and the
//! strategy list. One entity; every view reads it and observes it. It drains the feed
//! and the workers once a second (the feed's trades every 250 ms).

use std::collections::HashSet;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use gpui::{App, AppContext, Context, Entity, EventEmitter, Global, Task};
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

/// One agent of `agents/` with its running state (`norsty data agents`).
#[derive(Debug, Clone, Default)]
pub struct AgentInfo {
    pub name: String,
    pub description: String,
    pub kind: String,
    pub state: String,
    pub universe: Vec<String>,
    /// The LLM functions it calls.
    pub functions: Vec<String>,
    /// The command that starts it.
    pub start: String,
    /// Its processes on the running host now.
    pub running: u64,
    pub runs: u64,
    pub calls: u64,
    pub tokens: u64,
    pub usd: f64,
    /// When it last did something (epoch ms) and what.
    pub last_ms: Option<i64>,
    pub last: String,
}

impl AgentInfo {
    /// A process of it runs on the host now.
    pub fn active(&self) -> bool {
        self.running > 0 || self.state == "running"
    }
}

pub struct Hub {
    pub world: World,
    pub prefs: Prefs,
    pub symbol: String,
    pub list: usize,
    /// The desk as commands: every command run, in order (for the transcript).
    pub transcript: Vec<(i64, String)>,
    pub last_tick: TickOut,
    /// The live link: `norsty feed`.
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
    pub alpaca: Option<Value>,
    alpaca_rx: Option<Receiver<Result<Value, String>>>,
    /// The agents of `agents/` and their state.
    pub agents: Vec<AgentInfo>,
    /// The agent runtime as `norsty data agents` sees it: the running host's process table
    /// (with quotas and memory) and the journal's last runs; read every few seconds.
    pub runtime: Option<Value>,
    agents_rx: Option<Receiver<Result<Value, String>>>,
    agents_at: i64,
    /// The agents' log, newest first (`norsty data log`), read every few seconds.
    pub agent_log: Vec<Value>,
    log_rx: Option<Receiver<Result<Value, String>>>,
    log_at: i64,
    /// The agents' side read every quarter minute: `programs`, `autonomy` and `theses`.
    pub views: std::collections::HashMap<&'static str, Value>,
    views_rx: Vec<(&'static str, Receiver<Result<Value, String>>)>,
    views_at: i64,
    _tick: Task<()>,
}

/// The `norsty` binary the Terminal starts: the repository's release build, else the one on
/// the PATH.
pub(crate) fn norsty_bin() -> std::path::PathBuf {
    nt_data::paths::norsty_bin()
}

/// Which store a `norsty` call reads (stage D, the MVP): Lab and Agents always show the
/// demo's recorded run; the market and the companies show the demo too until the user
/// connects their own Alpaca paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Store {
    Market,
    Demo,
}

static OWN_ALPACA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the user connected their own Alpaca paper (then the market is real).
pub(crate) fn own_alpaca() -> bool {
    OWN_ALPACA.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn set_own_alpaca(on: bool) {
    OWN_ALPACA.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The demo store: the synthetic market, its SEC data and the agents' recorded run.
pub(crate) fn demo_dir() -> std::path::PathBuf {
    crate::prefs::dir().join("demo")
}

/// The commands of `norsty data` that read the agents' side (Lab and Agents).
const DEMO_VIEWS: [&str; 16] = [
    "log",
    "decisions",
    "atlas",
    "ledger",
    "agents",
    "evals",
    "memory",
    "ladder",
    "programs",
    "program",
    "theses",
    "autonomy",
    "sim",
    "search",
    "scenarios",
    "shadow",
];

/// The store a `norsty data` call goes to.
pub(crate) fn store_of(args: &[String]) -> Store {
    if args.first().is_some_and(|a| DEMO_VIEWS.contains(&a.as_str())) {
        Store::Demo
    } else {
        Store::Market
    }
}

/// A `norsty` command pointed at its store. A store named from outside (`NORSTY_DATA`, for
/// checks and screenshots) wins.
pub(crate) fn norsty(store: Store) -> std::process::Command {
    let mut c = std::process::Command::new(norsty_bin());
    let root = nt_data::paths::cli_root();
    c.current_dir(&root);
    if nt_data::paths::bundled() {
        // In the bundle the CLI's root is ~/.norsty: its store, an optional .env.
        if let Err(e) = std::fs::create_dir_all(&root) {
            eprintln!("cannot make {}: {e}", root.display());
        }
        c.env("NORSTY_ROOT", &root);
    }
    if std::env::var_os("NORSTY_DATA").is_none() && (store == Store::Demo || !own_alpaca()) {
        c.env("NORSTY_DATA", demo_dir());
    }
    c
}

/// Copies `from` into `to`, folders and files.
fn copy_tree(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Makes the demo store current before the feed starts on it: the prepared store (the
/// market, its SEC data, the agents' recorded run) is copied in on the first start or when
/// a newer one ships; then the market is built on to the last closed exchange day.
pub(crate) fn ensure_demo() {
    if std::env::var_os("NORSTY_DATA").is_some() {
        return;
    }
    let (demo, seed) = (demo_dir(), nt_data::paths::demo_seed());
    let mark = |dir: &std::path::Path| {
        std::fs::metadata(dir.join("programs.db")).map(|m| m.len().to_string()).ok()
    };
    let shipped = mark(&seed);
    let have = std::fs::read_to_string(demo.join(".seed")).ok();
    if shipped.is_some() && have != shipped {
        let fresh = (|| -> std::io::Result<()> {
            if demo.exists() {
                std::fs::remove_dir_all(&demo)?;
            }
            copy_tree(&seed, &demo)?;
            std::fs::write(demo.join(".seed"), shipped.as_deref().unwrap_or_default())
        })();
        if let Err(e) = fresh {
            eprintln!("demo: the prepared store did not copy: {e}");
        }
    }
    match norsty(Store::Demo).args(["data", "demo-ensure"]).arg(&demo).output() {
        Ok(o) if o.status.success() => {}
        Ok(o) => eprintln!("demo: {}", String::from_utf8_lossy(&o.stderr).trim()),
        Err(e) => eprintln!("demo: cannot start norsty: {e}"),
    }
}

/// Whether a word can be a ticker (`BRK.B` too).
pub fn is_ticker(s: &str) -> bool {
    (1..=10).contains(&s.len())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
        && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
}

/// The ticker sets of `tickers/*.tkrs` (plan 11.4): a name and its symbols, `#` lines and
/// blanks skipped, symbols split on commas and whitespace, `include "other"` pulling in
/// another set.
pub fn ticker_sets(dir: &std::path::Path) -> Vec<(String, Vec<String>)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let read =
        |name: &str| std::fs::read_to_string(dir.join(format!("{name}.tkrs"))).unwrap_or_default();
    fn expand(text: &str, read: &dyn Fn(&str) -> String, depth: u8, out: &mut Vec<String>) {
        for l in text.lines().map(str::trim).filter(|l| !l.starts_with('#') && !l.is_empty()) {
            if let Some(rest) = l.strip_prefix("include") {
                if depth < 4 {
                    expand(&read(rest.trim().trim_matches('"')), read, depth + 1, out);
                }
                continue;
            }
            for w in l.split(|c: char| c == ',' || c.is_whitespace()).filter(|w| !w.is_empty()) {
                let w = w.to_uppercase();
                if is_ticker(&w) && !out.contains(&w) {
                    out.push(w);
                }
            }
        }
    }
    let mut out: Vec<(String, Vec<String>)> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? != "tkrs" {
                return None;
            }
            let mut symbols = Vec::new();
            expand(&std::fs::read_to_string(&p).ok()?, &read, 0, &mut symbols);
            Some((p.file_stem()?.to_str()?.to_string(), symbols))
        })
        .collect();
    out.sort();
    out
}

/// The first list: fifty of the largest US companies, roughly by size, the first thirty on
/// the realtime stream (the demo market has all of them, stage D).
const CORE: [&str; 50] = [
    "NVDA", "AAPL", "MSFT", "GOOGL", "AMZN", "META", "AVGO", "TSLA", "LLY", "JPM", "V", "WMT",
    "ORCL", "MA", "XOM", "NFLX", "COST", "JNJ", "HD", "ABBV", "BAC", "PG", "UNH", "AMD", "KO",
    "GE", "CVX", "CSCO", "IBM", "CRM", "WFC", "MS", "GS", "MRK", "PEP", "TMO", "ABT", "MCD", "DIS",
    "CAT", "QCOM", "TXN", "AMAT", "ADBE", "INTC", "PFE", "COP", "BA", "HON", "CRWD",
];

/// The watchlists of the settings; on the first start the ticker sets of `tickers/` and the
/// automatic lists. The automatic lists are always there, after the user's own.
fn lists_of(prefs: &Prefs) -> Vec<WatchList> {
    let mut lists: Vec<WatchList> = prefs.watchlists.iter().filter(|l| !l.auto).cloned().collect();
    for l in &mut lists {
        let before = l.symbols.len();
        l.symbols.retain(|s| is_ticker(s));
        l.live = l.live.saturating_sub(before - l.symbols.len()).min(l.symbols.len());
    }
    if lists.is_empty() {
        lists.push(WatchList {
            name: "Core".into(),
            auto: false,
            rule: String::new(),
            symbols: CORE.iter().map(|s| s.to_string()).collect(),
            intent: Vec::new(),
            live: MAX_REALTIME,
        });
        for (name, symbols) in ticker_sets(&nt_data::paths::tickers()) {
            let live = symbols.len().min(MAX_REALTIME);
            lists.push(WatchList {
                name,
                auto: false,
                rule: String::new(),
                symbols,
                intent: Vec::new(),
                live,
            });
        }
    }
    for (name, rule) in AUTO_LISTS {
        lists.push(WatchList {
            name: name.into(),
            auto: true,
            rule: rule.into(),
            symbols: Vec::new(),
            intent: Vec::new(),
            live: 0,
        });
    }
    lists
}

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
            views: std::collections::HashMap::new(),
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

    /// Starts the links: the feed and the account's status.
    pub fn connect(&mut self) {
        self.feed = Feed::start();
        self.rt_sent.clear();
        self.snap_at = 0;
        self.movers_at = 0;
        self.alpaca_rx = Some(crate::feed::data_of(&["status"]));
    }

    /// The user connected their own Alpaca paper, or went back to the demo: the market
    /// switches stores, so the app starts again on the other one.
    pub fn use_own_alpaca(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.own_alpaca = on;
        self.prefs.save();
        set_own_alpaca(on);
        cx.restart();
    }

    /// The account's changes into the bell, and as notices: none for the first report (the
    /// book as it was when the app started), one for many at once, else one each.
    fn tell(&mut self, changes: Vec<Change>, first: bool, cx: &mut Context<Self>) {
        for c in &changes {
            self.note(c);
        }
        if first || changes.is_empty() {
            return;
        }
        if changes.len() > MANY_CHANGES {
            let opened = changes.iter().filter(|c| matches!(c, Change::PositionOpened(_))).count();
            let closed = changes.iter().filter(|c| matches!(c, Change::PositionClosed(_))).count();
            let symbols: Vec<String> = changes.iter().map(|c| change_text(c).3).collect();
            let mut unique = symbols;
            unique.sort();
            unique.dedup();
            let title = match (opened, closed) {
                (o, 0) if o > 0 => format!("{o} positions opened"),
                (0, c) if c > 0 => format!("{c} positions closed"),
                _ => format!("{} changes in the account", changes.len()),
            };
            cx.emit(HubEvent::Changes(title, unique.join(", ")));
            return;
        }
        for c in changes {
            cx.emit(HubEvent::Change(c));
        }
    }

    /// The Alpaca keys changed (Settings): ask again and restart the feed.
    pub fn relogin(&mut self) {
        self.feed = Feed::start();
        (self.positions_seen, self.orders_seen) = (false, false);
        self.rt_sent.clear();
        self.snap_at = 0;
        self.movers_at = 0;
        self.alpaca = None;
        self.alpaca_rx = Some(crate::feed::data_of(&["status"]));
    }

    /// Reads the agents again at the next second (after a file changed).
    pub fn refresh_agents(&mut self) {
        self.agents_at = 0;
    }

    /// The open list's realtime part (its top, at most 30).
    pub fn realtime(&self) -> Vec<String> {
        self.world
            .lists
            .get(self.list)
            .map(|l| {
                l.symbols
                    .iter()
                    .take(l.live.min(MAX_REALTIME))
                    .filter(|s| is_ticker(s))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn is_realtime(&self, s: &str) -> bool {
        self.world.realtime.iter().any(|x| x == s)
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

    fn sync_feed(&mut self) {
        let now = nt_data::now();
        let rt = self.realtime();
        let held: Vec<String> = self.world.positions.iter().map(|p| p.s.clone()).collect();
        let others: Vec<String> = self
            .world
            .lists
            .get(self.list)
            .map(|l| l.symbols.iter().skip(l.live.min(MAX_REALTIME)).cloned().collect())
            .unwrap_or_default();
        let Some(f) = self.feed.as_mut() else { return };
        if rt != self.rt_sent {
            f.send(&json!({"realtime": rt}));
            // A symbol new on the stream gets its history and a snapshot once.
            let new: Vec<String> =
                rt.iter().filter(|s| !self.rt_sent.contains(s)).cloned().collect();
            if !new.is_empty() {
                f.send(&json!({"snapshots": new}));
            }
            self.rt_sent = rt.clone();
        }
        if now - self.snap_at >= 120 {
            let mut all = rt;
            all.extend(others);
            all.extend(held);
            all.sort();
            all.dedup();
            if !all.is_empty() {
                f.send(&json!({"snapshots": all}));
            }
            self.snap_at = now;
        }
        if now - self.movers_at >= 60 {
            f.send(&json!({"movers": true}));
            self.movers_at = now;
        }
    }

    fn on_feed(&mut self, v: Value, cx: &mut Context<Self>) {
        match v["k"].as_str() {
            Some("t") => {
                if let (Some(s), Some(p)) = (v["s"].as_str(), v["p"].as_f64()) {
                    self.world.on_trade(
                        s,
                        p,
                        v["z"].as_f64().unwrap_or(0.0),
                        v["t"].as_f64().unwrap_or(0.0),
                    );
                }
            }
            Some("b") => {
                if let Some(s) = v["s"].as_str() {
                    let g = |k: &str| v[k].as_f64().unwrap_or(0.0);
                    self.world.on_bar(
                        s,
                        nt_data::Bar {
                            t: v["t"].as_i64().unwrap_or(0),
                            o: g("o"),
                            h: g("h"),
                            l: g("l"),
                            c: g("c"),
                            v: g("v"),
                        },
                    );
                }
            }
            Some("snap") => self.world.on_snapshot(&v),
            Some("account") => self.world.on_account(&v["account"]),
            Some("positions") => {
                let changes = self.world.on_positions(&v["list"]);
                let first = !std::mem::replace(&mut self.positions_seen, true);
                self.tell(changes, first, cx);
            }
            Some("orders") => {
                let changes = self.world.on_orders(&v["list"]);
                let first = !std::mem::replace(&mut self.orders_seen, true);
                self.tell(changes, first, cx);
            }
            Some("movers") => {
                let pairs = |k: &str, f: &str| -> Vec<(String, f64)> {
                    v[k].as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| {
                            Some((x["s"].as_str()?.to_string(), x[f].as_f64().unwrap_or(0.0)))
                        })
                        .collect()
                };
                self.world.movers =
                    (pairs("day", "chg"), pairs("m15", "chg"), pairs("volume", "v"));
                let sets = [
                    self.world.movers.0.clone(),
                    self.world.movers.1.clone(),
                    self.world.movers.2.clone(),
                ];
                for ((name, _), set) in AUTO_LISTS.iter().zip(sets) {
                    let syms: Vec<String> =
                        set.into_iter().map(|x| x.0).take(MAX_REALTIME * 2).collect();
                    for s in &syms {
                        self.world.ensure_symbol(s, "");
                    }
                    if let Some(l) = self.world.lists.iter_mut().find(|l| l.auto && l.name == *name)
                    {
                        l.live = syms.len().min(MAX_REALTIME);
                        l.symbols = syms;
                    }
                }
                self.snap_at = 0;
            }
            Some("stream") => {
                self.world.stream = (
                    v["state"].as_str().unwrap_or("").into(),
                    v["detail"].as_str().unwrap_or("").into(),
                );
                self.world.demo = v["demo"].as_bool().unwrap_or(false);
            }
            Some("session") => {
                // The demo's day starts again with an empty account: its first book is quiet.
                self.world.on_session(v["from"].as_i64().unwrap_or(i64::MAX));
                (self.positions_seen, self.orders_seen) = (false, false);
            }
            Some("realtime") => {
                self.world.realtime = v["symbols"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect();
            }
            Some("error") => {
                let line = format!(
                    "{}: {}",
                    v["what"].as_str().unwrap_or("feed"),
                    v["detail"].as_str().unwrap_or("")
                );
                self.world.logs.push(nt_data::LogLine {
                    t: nt_data::now(),
                    level: nt_data::Level::Warn,
                    target: "feed".into(),
                    job: String::new(),
                    text: line,
                });
            }
            _ => {}
        }
    }

    /// A change of the paper account as a notification of the bell.
    fn note(&mut self, c: &Change) {
        let (kind, title, body, s) = change_text(c);
        self.world.notify(kind, &title, &body, Some(&s));
    }

    fn tick(&mut self, second: bool, cx: &mut Context<Self>) {
        if let Some(f) = &self.feed {
            for v in f.drain() {
                self.on_feed(v, cx);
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
            self.alpaca = Some(r.unwrap_or_else(|e| json!({"ok": false, "error": e})));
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
            if let Ok(v) = &r {
                self.runtime = Some(v.clone());
            }
            if let Ok(v) = r {
                let strs = |x: &Value| -> Vec<String> {
                    x.as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|s| s.as_str().map(str::to_string))
                        .collect()
                };
                self.agents = v["agents"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|a| AgentInfo {
                        name: a["name"].as_str().unwrap_or("").into(),
                        description: a["description"].as_str().unwrap_or("").into(),
                        kind: a["type"].as_str().unwrap_or("").into(),
                        state: a["state"].as_str().unwrap_or("stopped").into(),
                        universe: strs(&a["universe"]),
                        functions: strs(&a["functions"]),
                        start: a["start"].as_str().unwrap_or("").into(),
                        running: a["running"].as_u64().unwrap_or(0),
                        runs: a["runs"].as_u64().unwrap_or(0),
                        calls: a["calls"].as_u64().unwrap_or(0),
                        tokens: a["tokens"].as_u64().unwrap_or(0),
                        usd: a["usd"].as_f64().unwrap_or(0.0),
                        last_ms: a["last_ms"].as_i64(),
                        last: a["last"].as_str().unwrap_or("").into(),
                    })
                    .collect();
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
                self.agent_log = v["rows"].as_array().cloned().unwrap_or_default();
            }
            self.log_rx = None;
        }
        if self.views_rx.is_empty() && now - self.views_at >= 15 {
            self.views_at = now;
            for v in ["programs", "autonomy", "theses"] {
                self.views_rx.push((v, crate::feed::data_of(&[v])));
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
        for (k, r) in came {
            if let Ok(v) = r {
                self.views.insert(k, v);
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
            match r {
                Ok(v) => {
                    self.world.put_bars(
                        &s,
                        crate::feed::bars_of(&v["d"]),
                        crate::feed::bars_of(&v["m"]),
                    );
                    self.loaded.insert(s.clone());
                    if let Some(e) = v["refresh"]["error"].as_str() {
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
                && let Some(n) = v["items"]
                    .as_array()
                    .and_then(|a| a.iter().find(|x| x["s"] == s.as_str()))
                    .and_then(|x| x["name"].as_str())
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
            match r {
                Ok(v) => {
                    let items: Vec<nt_data::News> = v["items"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|n| nt_data::News {
                            id: n["id"].as_u64().unwrap_or(0),
                            t: n["t"].as_i64().unwrap_or(0),
                            symbols: n["symbols"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|x| x.as_str().map(str::to_string))
                                .collect(),
                            source: n["source"].as_str().unwrap_or("").into(),
                            headline: n["headline"].as_str().unwrap_or("").into(),
                            body: n["summary"].as_str().unwrap_or("").into(),
                            sentiment: 0.0,
                            kind: "news".into(),
                            url: n["url"].as_str().unwrap_or("").into(),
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

    pub fn list_symbols(&self) -> Vec<String> {
        self.world.lists.get(self.list).map(|l| l.symbols.clone()).unwrap_or_default()
    }

    /// Next or previous symbol in the open list.
    pub fn step_symbol(&mut self, d: isize, cx: &mut Context<Self>) {
        let syms = self.list_symbols();
        if syms.is_empty() {
            return;
        }
        let i = syms
            .iter()
            .position(|s| *s == self.symbol)
            .map_or(0, |i| (i as isize + d).rem_euclid(syms.len() as isize) as usize);
        let s = syms[i].clone();
        self.set_symbol(&s, cx);
    }

    pub fn step_list(&mut self, d: isize, cx: &mut Context<Self>) {
        let n = self.world.lists.len() as isize;
        if n == 0 {
            return;
        }
        let i = (self.list as isize + d).rem_euclid(n) as usize;
        self.set_list(i, cx);
    }

    /// Open list `i`: its top goes on the stream.
    pub fn set_list(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.world.lists.len() {
            return;
        }
        self.list = i;
        self.prefs.list = i;
        self.snap_at = 0;
        self.log_cmd(&format!("list {}", self.world.lists[i].name));
        self.save();
        cx.notify();
    }

    /// Keeps the user's lists in the settings.
    fn save_lists(&mut self) {
        self.prefs.watchlists = self.world.lists.iter().filter(|l| !l.auto).cloned().collect();
        self.save();
    }

    /// Add `s` to list `i` (a list of the user's own): to its realtime top while there is
    /// room, else below.
    pub fn add_to(&mut self, s: &str, i: usize, cx: &mut Context<Self>) -> Option<String> {
        let s = s.trim().to_uppercase();
        self.world.ensure_symbol(&s, "");
        let l = self.world.lists.get_mut(i).filter(|l| !l.auto)?;
        if !l.symbols.contains(&s) {
            if l.live < MAX_REALTIME {
                l.symbols.insert(l.live, s.clone());
                l.live += 1;
            } else {
                l.symbols.push(s.clone());
            }
        }
        let n = l.name.clone();
        self.log_cmd(&format!("watch add {s} \"{n}\""));
        self.save_lists();
        self.snap_at = 0;
        cx.notify();
        Some(n)
    }

    /// Remove `s` from list `i`.
    pub fn remove_from(&mut self, s: &str, i: usize, cx: &mut Context<Self>) -> Option<String> {
        let l = self.world.lists.get_mut(i).filter(|l| !l.auto)?;
        if let Some(k) = l.symbols.iter().position(|x| x == s) {
            l.symbols.remove(k);
            if k < l.live {
                l.live -= 1;
            }
        }
        l.intent.retain(|(x, _)| x != s);
        let n = l.name.clone();
        self.log_cmd(&format!("watch remove {s} \"{n}\""));
        self.save_lists();
        cx.notify();
        Some(n)
    }

    /// Moves `s` between the realtime top and the rest of the open list; `false` when the
    /// top is full (30).
    pub fn move_realtime(&mut self, s: &str, up: bool, cx: &mut Context<Self>) -> bool {
        let i = self.list;
        let Some(l) = self.world.lists.get_mut(i).filter(|l| !l.auto) else { return false };
        let Some(k) = l.symbols.iter().position(|x| x == s) else { return false };
        if up && k >= l.live {
            if l.live >= MAX_REALTIME {
                return false;
            }
            let x = l.symbols.remove(k);
            l.symbols.insert(l.live, x);
            l.live += 1;
        } else if !up && k < l.live {
            let x = l.symbols.remove(k);
            l.live -= 1;
            l.symbols.insert(l.live, x);
        }
        self.log_cmd(&format!("watch {} {s}", if up { "realtime" } else { "rest" }));
        self.save_lists();
        cx.notify();
        true
    }

    /// A new list, opened at once.
    pub fn create_list(&mut self, name: &str, symbols: Vec<String>, cx: &mut Context<Self>) {
        for s in &symbols {
            self.world.ensure_symbol(s, "");
        }
        let at = self.world.lists.iter().position(|l| l.auto).unwrap_or(self.world.lists.len());
        let live = symbols.len().min(MAX_REALTIME);
        self.world.lists.insert(
            at,
            WatchList {
                name: name.to_string(),
                auto: false,
                rule: String::new(),
                symbols,
                intent: Vec::new(),
                live,
            },
        );
        self.log_cmd(&format!("list new \"{name}\""));
        self.save_lists();
        self.set_list(at, cx);
    }

    pub fn rename_list(&mut self, i: usize, name: &str, cx: &mut Context<Self>) {
        if let Some(l) = self.world.lists.get_mut(i).filter(|l| !l.auto) {
            l.name = name.to_string();
        }
        self.log_cmd(&format!("list rename \"{name}\""));
        self.save_lists();
        cx.notify();
    }

    /// Delete list `i` (one of the user's own, never the last of them).
    pub fn delete_list(&mut self, i: usize, cx: &mut Context<Self>) -> Option<String> {
        let own = self.world.lists.iter().filter(|l| !l.auto).count();
        if own <= 1 || self.world.lists.get(i).is_none_or(|l| l.auto) {
            return None;
        }
        let l = self.world.lists.remove(i);
        self.log_cmd(&format!("list delete \"{}\"", l.name));
        self.save_lists();
        self.set_list(i.saturating_sub(1), cx);
        Some(l.name)
    }

    pub fn toggle_watch(&mut self, cx: &mut Context<Self>) {
        let s = self.symbol.clone();
        let i = self.list;
        if self.world.lists.get(i).is_some_and(|l| l.symbols.contains(&s)) {
            self.remove_from(&s, i, cx);
        } else {
            self.add_to(&s, i, cx);
        }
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
