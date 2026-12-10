//! The window: the header (the sections Market, Lab and Agents, the
//! balance of the paper account, the bell and Settings), the section in the middle, the
//! desk's windows (agents are talked to in them), the status line, and everything that
//! floats over them: palette, `:` line, hotkeys overlay, modal dialogs, the account's pop-ups, toasts
//! and hint mode. Every command runs through [`Shell::run`].

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, Global,
    MouseButton, Render, SharedString, Subscription, WeakEntity, Window, anchored, deferred, div,
    linear_color_stop, linear_gradient, point, prelude::*, px, relative,
};
use nt_data::{OrderStatus, cal};
use nt_kit::desk::{Desk, DeskEvent, Rect};
use nt_kit::input::{InputEvent, TextInput};
use nt_kit::overlay::{Entry, Menu, MenuEvent, ToastKind, Toasts, modal};
use nt_kit::theme::{self as t, big, cap, num};
use nt_kit::{Icon, btn, icon, icon_btn};

use crate::cmds::{self, Run, key_label};
use crate::hub::{Hub, HubEvent, hub};
use crate::market::Market;
use crate::palette::{Palette, PaletteEvent, PaletteMode, Pick};
use crate::places;

/// What the shell was asked to do at start (`--page`, `--shot`, `--gallery`).
#[derive(Debug, Clone, Default)]
pub struct StartOpts {
    pub page: Option<String>,
    pub shot: Option<String>,
    pub gallery: bool,
    pub no_splash: bool,
    pub ask: Option<String>,
    /// The control port for end-to-end checks (`--control <port>`).
    pub control: Option<u16>,
    /// The Lab on a file at start (`--run <file>`).
    pub run: Option<(std::path::PathBuf, bool)>,
}

/// The sections of the window, in order (plan R8, 2026-12-08): Market, Lab (the programs
/// with their gates, and research) and Agents (the runtime, theses, the autonomous mode);
/// Company, Settings and the program reader are windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Research,
    Agents,
}

impl Section {
    pub fn key(self) -> &'static str {
        match self {
            Section::Research => "research",
            Section::Agents => "agents",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            // Lab and Agents became one section on 2026-12-09.
            "lab" | "agents" => Section::Agents,
            _ => Section::Research,
        }
    }
}

/// A modal dialog.
pub struct ModalSpec {
    pub title: SharedString,
    pub body: SharedString,
    /// A word the user must type to confirm (the kill switch).
    pub word: Option<&'static str>,
    pub ok: SharedString,
    pub danger: bool,
    pub action: ModalAction,
    pub extra: Option<AnyView>,
}

#[derive(Debug, Clone)]
pub enum ModalAction {
    None,
    Kill,
    Quit,
}

/// A pop-up at the top right: an order made or filled, a position opened or closed. A
/// click opens the Market on its symbol.
struct Notice {
    at: Instant,
    title: String,
    body: String,
    symbol: String,
    good: Option<bool>,
}

pub struct Shell {
    hub: Entity<Hub>,
    pub market: Entity<Market>,
    pub desk: Entity<Desk>,
    pub toasts: Entity<Toasts>,
    focus: FocusHandle,
    palette: Option<(Entity<Palette>, Subscription)>,
    modal: Option<ModalSpec>,
    modal_input: Option<(Entity<TextInput>, Subscription)>,
    hotkeys: bool,
    hints: Option<String>,
    kill_wave: Option<Instant>,
    /// The balance chip's popover: the paper account.
    balance_open: bool,
    /// The MVP window is open (stage D).
    mvp_open: bool,
    /// A context menu opened from anywhere (right click on a row, a card, a chip).
    ctx_menu: Option<(Entity<Menu>, gpui::Point<gpui::Pixels>, Subscription)>,
    confirm_cb: Option<Box<dyn FnOnce(&mut Window, &mut App)>>,
    /// The section in the middle.
    pub section: Section,
    agents_page: Option<AnyView>,
    /// A one-line question (a list's name): the field and what to do with the answer.
    prompt: Option<Prompt>,
    notices: Vec<Notice>,
    /// The kill switch is on (`norsty halt --all`).
    halted: bool,
    region: usize,
    frames: Vec<Instant>,
    start: StartOpts,
    started: Instant,
    shot_done: bool,
    /// The pixel inspector: the last ⌥-clicks (at most two), in window pixels.
    inspect: Vec<gpui::Point<gpui::Pixels>>,
    line_history: Vec<String>,
    tray: Option<nt_mac::tray::Tray>,
    hint_targets: Vec<(gpui::Bounds<gpui::Pixels>, SharedString)>,
    _tray_poll: Option<gpui::Task<()>>,
    _subs: Vec<Subscription>,
}

struct ShellGlobal(WeakEntity<Shell>);
impl Global for ShellGlobal {}

fn shell(cx: &App) -> Option<Entity<Shell>> {
    cx.try_global::<ShellGlobal>().and_then(|g| g.0.upgrade())
}

/// A program's reader window: its text, checker, gates, versions and where it fired.
pub fn open_program(cx: &mut App, name: &str, w: &mut Window) {
    let name = name.to_string();
    with_shell(cx, w, move |s, w, cx| {
        s.open_place_with("program", Some(places::Arg::Symbol(name)), w, cx)
    });
}

/// Run a command from anywhere (deferred, so the caller's entity is free again).
pub fn run_with(cx: &mut App, id: &str, w: &mut Window) {
    let id = id.to_string();
    w.defer(cx, move |w, cx| {
        if let Some(s) = shell(cx) {
            s.update(cx, |s, cx| s.run(&id, w, cx));
        }
    });
}

pub fn toast(cx: &mut App, title: &str, body: &str, kind: ToastKind) {
    let (title, body) = (title.to_string(), body.to_string());
    if let Some(s) = shell(cx) {
        let toasts = s.read(cx).toasts.clone();
        cx.defer(move |cx| toasts.update(cx, |t, cx| t.push(title, body, kind, cx)));
    }
}

fn with_shell(
    cx: &mut App,
    w: &mut Window,
    f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) {
    w.defer(cx, move |w, cx| {
        if let Some(s) = shell(cx) {
            s.update(cx, |s, cx| f(s, w, cx));
        }
    });
}

/// An agent's window in the middle of the Terminal (plan P1e: agents are talked to in
/// windows, tiled like charts).
pub fn open_agent_tab(cx: &mut App, name: &str, w: &mut Window) {
    let name = name.to_string();
    with_shell(cx, w, move |s, w, cx| {
        s.open_place_with("agent", Some(places::Arg::Symbol(name)), w, cx)
    });
}

/// The company window of a symbol: its profile, filings and news.
pub fn open_company(cx: &mut App, sym: &str, w: &mut Window) {
    let sym = sym.to_string();
    with_shell(cx, w, move |s, w, cx| {
        s.open_place_with("company", Some(places::Arg::Symbol(sym)), w, cx)
    });
}

/// The agents working on a symbol, with what they decided on it.
pub fn open_agents_on(cx: &mut App, sym: &str, w: &mut Window) {
    let sym = sym.to_string();
    with_shell(cx, w, move |s, w, cx| {
        s.open_place_with("agentsOn", Some(places::Arg::Symbol(sym)), w, cx)
    });
}

/// A position's (by symbol) or an order's (by id) window with the agents' reasons.
pub fn open_detail(cx: &mut App, kind: &str, id: &str, w: &mut Window) {
    let (kind, id) = (kind.to_string(), id.to_string());
    with_shell(cx, w, move |s, w, cx| {
        let key = if kind == "order" { "order" } else { "position" };
        s.open_place_with(key, Some(places::Arg::Symbol(id)), w, cx);
    });
}

/// What a context menu does with the picked id.
pub type PickCb = Box<dyn FnOnce(&str, &mut Window, &mut App)>;
/// What a prompt does with the typed text.
pub type TextCb = Box<dyn FnOnce(String, &mut Window, &mut App)>;

/// A one-line question over the desk.
pub struct Prompt {
    title: SharedString,
    body: SharedString,
    ok: SharedString,
    input: Entity<TextInput>,
    cb: Option<TextCb>,
    _sub: Subscription,
}

/// A context menu at `at` (window coordinates); `f` gets the picked id after the menu closed.
pub fn context_menu(
    cx: &mut App,
    w: &mut Window,
    at: gpui::Point<gpui::Pixels>,
    entries: Vec<Entry>,
    width: f32,
    f: impl FnOnce(&str, &mut Window, &mut App) + 'static,
) {
    with_shell(cx, w, move |s, w, cx| s.show_menu(at, entries, width, Box::new(f), w, cx));
}

/// Ask for one line of text: a name, a rule.
pub fn ask_text(
    cx: &mut App,
    w: &mut Window,
    title: &str,
    body: &str,
    initial: &str,
    ok: &str,
    f: impl FnOnce(String, &mut Window, &mut App) + 'static,
) {
    let (title, body, initial, ok) =
        (title.to_string(), body.to_string(), initial.to_string(), ok.to_string());
    with_shell(cx, w, move |s, w, cx| s.show_prompt(title, body, initial, ok, Box::new(f), w, cx));
}

/// Ask before doing something that cannot be undone; `f` runs on OK.
pub fn confirm(
    cx: &mut App,
    w: &mut Window,
    title: &str,
    body: &str,
    ok: &str,
    danger: bool,
    f: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    let (title, body, ok) = (title.to_string(), body.to_string(), ok.to_string());
    with_shell(cx, w, move |s, _, cx| {
        s.modal = Some(ModalSpec {
            title: title.into(),
            body: body.into(),
            word: None,
            ok: ok.into(),
            danger,
            action: ModalAction::None,
            extra: None,
        });
        s.confirm_cb = Some(Box::new(f));
        cx.notify();
    });
}

impl Shell {
    pub fn new(start: StartOpts, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let hub = hub(cx);
        let prefs0 = hub.read(cx).prefs.clone();
        crate::hub::apply_motion(&prefs0, cx);
        let market = cx.new(Market::new);
        let desk = cx.new(|_| Desk::new());
        let toasts = cx.new(|_| Toasts::new());
        cx.set_global(ShellGlobal(cx.entity().downgrade()));
        let subs = vec![
            cx.observe(&hub, |_, _, cx| cx.notify()),
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&desk, |s: &mut Shell, _, e: &DeskEvent, cx| {
                if matches!(e, DeskEvent::Changed | DeskEvent::Closed(_)) {
                    s.save_windows(cx);
                }
            }),
            cx.subscribe(&hub, |s: &mut Shell, _, e: &HubEvent, cx| {
                if let HubEvent::Changes(title, body) = e {
                    if s.hub.read(cx).prefs.sounds {
                        nt_mac::sound("Tink");
                    }
                    s.notices.insert(
                        0,
                        Notice {
                            at: Instant::now(),
                            title: title.clone(),
                            body: body.clone(),
                            symbol: String::new(),
                            good: None,
                        },
                    );
                    s.notices.truncate(5);
                    cx.notify();
                }
                if let HubEvent::Change(c) = e {
                    let (_, title, body, symbol) = crate::hub::change_text(c);
                    let good = match c {
                        nt_data::Change::OrderFilled(o) => Some(o.side == nt_data::Side::Buy),
                        nt_data::Change::PositionOpened(_) => Some(true),
                        nt_data::Change::PositionClosed(_) => Some(false),
                        _ => None,
                    };
                    let p = &s.hub.read(cx).prefs;
                    if p.sounds {
                        nt_mac::sound("Tink");
                    }
                    if p.os_notifications {
                        nt_mac::notify(&format!("Norsty: {title}"), &body);
                    }
                    s.notices.insert(0, Notice { at: Instant::now(), title, body, symbol, good });
                    s.notices.truncate(5);
                    cx.notify();
                }
            }),
        ];
        let focus = cx.focus_handle();
        let section = Section::parse(&prefs0.section);
        let mut s = Self {
            hub,
            market,
            desk,
            toasts,
            focus,
            palette: None,
            modal: None,
            modal_input: None,
            hotkeys: false,
            hints: None,
            kill_wave: None,
            balance_open: false,
            mvp_open: false,
            ctx_menu: None,
            confirm_cb: None,
            section,
            agents_page: None,
            prompt: None,
            notices: Vec::new(),
            halted: false,
            region: 1,
            frames: Vec::new(),
            start,
            started: Instant::now(),
            shot_done: false,
            inspect: Vec::new(),
            line_history: Vec::new(),
            tray: None,
            hint_targets: Vec::new(),
            _tray_poll: None,
            _subs: subs,
        };
        if let Some(port) = crate::control::port(s.start.control) {
            crate::control::start(port, w, cx);
        }
        if s.start.shot.is_none() {
            s.tray = nt_mac::tray::Tray::new();
            s._tray_poll = Some(cx.spawn_in(w, async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(150)).await;
                    if this.update_in(cx, |s, w, cx| s.tray_clicks(w, cx)).is_err() {
                        break;
                    }
                }
            }));
        }
        // Restore the windows that were open.
        let open = s.hub.read(cx).prefs.open_windows.clone();
        for k in open {
            s.open_place(&k, w, cx);
        }
        if let Some(p) = s.start.page.clone() {
            if p == "balance" {
                s.balance_open = true;
            } else if p == "mvp" {
                s.mvp_open = true;
            } else if let Some(name) = p.strip_prefix("program:") {
                s.open_place_with("program", Some(places::Arg::Symbol(name.to_string())), w, cx);
            } else if p == "company" {
                // The company of the open symbol, as the menu opens it.
                let sym = s.hub.read(cx).symbol.clone();
                s.open_place_with("company", Some(places::Arg::Symbol(sym)), w, cx);
            } else {
                s.open_place(&p, w, cx);
            }
        }
        if s.start.run.is_some() {
            s.set_section(Section::Agents, w, cx);
        }
        lab_socket(w, cx);
        if s.start.gallery {
            s.open_place("kit", w, cx);
        }
        let sec = s.section;
        s.set_section(sec, w, cx);
        s
    }

    /// The menu-bar item: the open positions, most profitable first (2026-11-30: no orders).
    fn tray_lists(&self, cx: &App) -> (Vec<(String, String)>, f64) {
        let w = &self.hub.read(cx).world;
        let mut pos: Vec<_> = w
            .positions
            .iter()
            .map(|p| (p.s.clone(), p.qty, w.pl(p), w.pl(p) / (p.avg * p.qty.abs() as f64).max(1.0)))
            .collect();
        pos.sort_by(|a, b| b.2.total_cmp(&a.2));
        let positions = pos
            .iter()
            .map(|(s, q, pl, r)| {
                (
                    s.clone(),
                    format!(
                        "{s:<6} x{}{}   {}{:.0}   {:+.1} %",
                        q.abs(),
                        if *q < 0 { " short" } else { "" },
                        if *pl >= 0.0 { "+$" } else { "−$" },
                        pl.abs(),
                        r * 100.0
                    ),
                )
            })
            .collect();
        let total = pos.iter().map(|p| p.2).sum();
        (positions, total)
    }

    fn tray_clicks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(tray) = &self.tray else { return };
        let (positions, total) = self.tray_lists(cx);
        tray.update(&positions, total);
        for tag in nt_mac::tray::take_clicks() {
            use nt_mac::tray::{OPEN, POSITION, QUIT};
            match tag {
                QUIT => cx.quit(),
                OPEN => {}
                _ => {
                    if let Some(s) =
                        positions.get((tag - POSITION).max(0) as usize).map(|p| p.0.clone())
                    {
                        self.hub.update(cx, |h, cx| h.set_symbol(&s, cx));
                        self.set_section(Section::Research, w, cx);
                    }
                }
            }
            cx.activate(true);
            w.activate_window();
        }
    }

    fn save_windows(&mut self, cx: &mut Context<Self>) {
        let d = self.desk.read(cx);
        let open: Vec<String> =
            d.wins.iter().filter(|w| places::persists(&w.key)).map(|w| w.key.to_string()).collect();
        let rects: Vec<crate::prefs::WinRect> = d
            .wins
            .iter()
            .map(|w| crate::prefs::WinRect {
                key: w.key.to_string(),
                x: w.rect.x,
                y: w.rect.y,
                w: w.rect.w,
                h: w.rect.h,
            })
            .collect();
        self.hub.update(cx, |h, _| {
            for r in rects {
                h.prefs.windows.retain(|x| x.key != r.key);
                h.prefs.windows.push(r);
            }
            h.prefs.open_windows = open;
            h.save();
        });
    }

    /// Puts a section in the middle and remembers it.
    pub fn set_section(&mut self, sec: Section, w: &mut Window, cx: &mut Context<Self>) {
        self.section = sec;
        self.hub.update(cx, |h, _| {
            h.prefs.section = sec.key().into();
            h.log_cmd(sec.key());
            h.save();
        });
        self.focus_market(w, cx);
        cx.notify();
    }

    /// The sections' switch in the header.
    fn section_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let tab = |sec: Section, label: &'static str, key: &'static str, on: bool| {
            div()
                .id(SharedString::from(format!("section-{}", sec.key())))
                .flex()
                .items_center()
                .gap(px(6.))
                .h_full()
                .px(px(14.))
                .cursor_pointer()
                .border_b_2()
                .border_color(if on { t::acc_hi() } else { t::alpha(t::acc(), 0.0) })
                .when(on, |d| d.bg(t::alpha(t::acc(), 0.08)))
                .hover(|d| d.bg(t::c(0.06)))
                .child(big(label, 14.0, if on { t::text() } else { t::dim() }))
                .child(num(key, 9.0, t::faint()))
        };
        div()
            .flex()
            .h_full()
            .items_center()
            .child(
                tab(Section::Research, "RESEARCH", "⌘1", self.section == Section::Research)
                    .on_click(cx.listener(|s, _, w, cx| s.run("research", w, cx))),
            )
            .child(
                tab(Section::Agents, "AGENTS", "⌘2", self.section == Section::Agents)
                    .on_click(cx.listener(|s, _, w, cx| s.run("agents", w, cx))),
            )
            .into_any_element()
    }

    pub fn open_place(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.open_place_with(key, None, w, cx)
    }

    pub fn open_place_with(
        &mut self,
        key: &str,
        arg: Option<places::Arg>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key {
            "research" | "market" => return self.set_section(Section::Research, w, cx),
            "agents" | "lab" => return self.set_section(Section::Agents, w, cx),
            "data" | "system" => {
                return self.open_place_with("settings", Some(places::Arg::Tab(2)), w, cx);
            }
            _ => {}
        }
        let wkey = places::window_key(key, arg.as_ref());
        if self.desk.read(cx).is_open(&wkey) && arg.is_none() {
            self.desk.update(cx, |d, cx| d.raise(&wkey, cx));
            return;
        }
        if self.desk.read(cx).is_open(&wkey) {
            self.desk.update(cx, |d, cx| d.close(&wkey, cx));
        }
        let Some(p) = places::make(key, arg, w, cx) else {
            self.toasts
                .update(cx, |t, cx| t.push("Not here yet", key.to_string(), ToastKind::Warn, cx));
            return;
        };
        // A saved size much smaller than the place's own (an older, smaller layout) gives way to it.
        let saved =
            self.hub.read(cx).prefs.rect(&wkey).map(|r| Rect { x: r.x, y: r.y, w: r.w, h: r.h });
        let rect = match (saved, p.rect) {
            (Some(s), Some(d)) if s.w < d.w * 0.7 => Some(d),
            (s, d) => s.or(d),
        };
        self.desk.update(cx, |d, cx| d.open(wkey, p.title, p.code, p.icon, p.view, rect, cx));
        self.hub.update(cx, |h, _| h.log_cmd(&format!("open {key}")));
    }

    fn open_palette(&mut self, mode: PaletteMode, w: &mut Window, cx: &mut Context<Self>) {
        let hist = self.line_history.clone();
        let p = cx.new(|cx| Palette::new(mode, hist, w, cx));
        let sub = cx.subscribe_in(&p, w, |s: &mut Shell, _, e: &PaletteEvent, w, cx| {
            let pick = match e {
                PaletteEvent::Pick(p) => Some(p.clone()),
                PaletteEvent::Close => None,
            };
            s.palette = None;
            s.focus_market(w, cx);
            match pick {
                Some(Pick::Symbol(sym)) => {
                    s.hub.update(cx, |h, cx| h.set_symbol(&sym, cx));
                    s.set_section(Section::Research, w, cx);
                }
                Some(Pick::Command(id)) => s.run(id, w, cx),
                Some(Pick::Line(l)) => {
                    s.line_history.push(l.clone());
                    s.run_line(&l, w, cx);
                }
                None => {}
            }
            cx.notify();
        });
        let f = p.read(cx).focus_handle(cx);
        w.focus(&f, cx);
        self.palette = Some((p, sub));
        cx.notify();
    }

    /// Focus back to the section in the middle.
    fn focus_market(&self, w: &mut Window, cx: &mut Context<Self>) {
        let f = self.market.read(cx).focus.clone();
        w.focus(&f, cx);
    }

    /// The `:` line: `symbol AMD`, `tf 1H`, `open settings`, a command name.
    fn run_line(&mut self, l: &str, w: &mut Window, cx: &mut Context<Self>) {
        let mut it = l.split_whitespace();
        let head = it.next().unwrap_or("");
        let rest: Vec<&str> = it.collect();
        match (head, rest.first().copied()) {
            ("symbol" | "s", Some(sym)) => {
                let sym = sym.to_uppercase();
                self.hub.update(cx, |h, cx| h.set_symbol(&sym, cx));
                self.set_section(Section::Research, w, cx);
            }
            ("tf" | "timeframe", Some(tf)) => {
                if let Some(tf) = nt_data::Tf::parse(tf) {
                    self.market.update(cx, |m, cx| m.set_tf(tf, cx));
                }
            }
            ("open", Some(p)) => self.open_place(p, w, cx),
            ("help", _) => self.hotkeys = true,
            (name, _) => {
                if let Some(c) = cmds::by_name(name) {
                    self.run(c.id, w, cx);
                } else if name.len() <= 6 && name.chars().all(|c| c.is_ascii_alphabetic()) {
                    let sym = name.to_uppercase();
                    self.hub.update(cx, |h, cx| h.set_symbol(&sym, cx));
                    self.set_section(Section::Research, w, cx);
                } else {
                    self.toasts.update(cx, |t, cx| {
                        t.push("Unknown command", format!(":{l}"), ToastKind::Warn, cx)
                    });
                }
            }
        }
    }

    pub fn run(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        // Chart commands go to the Market first.
        if cmds::by_id(id).is_some_and(|c| c.group == "Chart") {
            let done = self.market.update(cx, |m, cx| m.run_chart(id, w, cx));
            if done {
                return;
            }
        }
        if id != "escape" {
            self.hub.update(cx, |h, _| h.log_cmd(cmds::by_id(id).map_or(id, |c| c.cli)));
        }
        match id {
            "everything" => self.open_palette(PaletteMode::Everything, w, cx),
            "tickers" => self.open_palette(PaletteMode::Tickers, w, cx),
            "commands" => self.open_palette(PaletteMode::Commands, w, cx),
            "commandLine" => self.open_palette(PaletteMode::Line, w, cx),
            "research" | "market" => self.set_section(Section::Research, w, cx),
            "agents" | "lab" => self.set_section(Section::Agents, w, cx),
            "company" => {
                let sym = self.hub.read(cx).symbol.clone();
                self.open_place_with("company", Some(places::Arg::Symbol(sym)), w, cx);
            }
            "data" => self.open_place_with("settings", Some(places::Arg::Tab(2)), w, cx),
            "watchlist" => self.hub.update(cx, |h, cx| {
                h.prefs.watch_panel = !h.prefs.watch_panel;
                h.save();
                cx.notify();
            }),
            "agentsPanel" => self.hub.update(cx, |h, cx| {
                h.prefs.agents_panel = !h.prefs.agents_panel;
                h.save();
                cx.notify();
            }),
            "symbolPrev" => self.hub.update(cx, |h, cx| h.step_symbol(-1, cx)),
            "symbolNext" => self.hub.update(cx, |h, cx| h.step_symbol(1, cx)),
            "listNext" => self.hub.update(cx, |h, cx| h.step_list(1, cx)),
            "listPrev" => self.hub.update(cx, |h, cx| h.step_list(-1, cx)),
            "closeWindow" => {
                self.desk.update(cx, |d, cx| {
                    d.close_top(cx);
                });
            }
            "nextWindow" => self.desk.update(cx, |d, cx| d.cycle(cx)),
            "snapLeft" => self.desk.update(cx, |d, cx| d.snap_top("left", cx)),
            "snapRight" => self.desk.update(cx, |d, cx| d.snap_top("right", cx)),
            "snapUp" => self.desk.update(cx, |d, cx| d.snap_top("up", cx)),
            "snapDown" => self.desk.update(cx, |d, cx| d.snap_top("down", cx)),
            "regionNext" | "regionPrev" => {
                self.cycle_region(if id == "regionNext" { 1 } else { -1 }, w, cx)
            }
            "hints" | "hintsAll" => {
                self.hints = Some(String::new());
                w.focus(&self.focus, cx);
            }
            "hotkeys" => self.hotkeys = !self.hotkeys,
            "fullscreen" => w.toggle_fullscreen(),
            "escape" => self.escape(w, cx),
            "quit" => {
                let on_quit = self.hub.read(cx).prefs.on_quit.clone();
                match on_quit.as_str() {
                    "quit" => cx.quit(),
                    "hide" => cx.hide(),
                    _ => {
                        self.modal = Some(ModalSpec {
                            title: "Quit Norsty Terminal?".into(),
                            body: "Hide in the menu bar keeps the feed and the agents' view running; quit stops everything in this process.".into(),
                            word: None,
                            ok: "Quit".into(),
                            danger: false,
                            action: ModalAction::Quit,
                            extra: None,
                        });
                    }
                }
            }
            "kill" => {
                if self.hub.read(cx).world.killed {
                    self.toasts.update(cx, |t, cx| {
                        t.push(
                            "Halted",
                            "Alpaca blocks trading on the paper account; resume it there",
                            ToastKind::Warn,
                            cx,
                        )
                    });
                } else {
                    self.modal = Some(ModalSpec {
                        title: "Kill switch".into(),
                        body: "Halt every account: the agents' programs send no new order (the stops at the broker stay). Type KILL.".into(),
                        word: Some("KILL"),
                        ok: "Kill".into(),
                        danger: true,
                        action: ModalAction::Kill,
                        extra: None,
                    });
                }
            }
            "book" | "bookOrders" => {
                let k = if id == "book" { 0 } else { 1 };
                self.market.update(cx, |m, cx| {
                    m.bottom_tab = k;
                    cx.notify();
                });
                self.set_section(Section::Research, w, cx);
            }
            "balance" => {
                self.balance_open = !self.balance_open;
                cx.notify();
            }
            "mvp" => {
                self.mvp_open = !self.mvp_open;
                cx.notify();
            }
            "snapshot" => self.snapshot(None, w, cx),
            "export" => {
                let b = {
                    let m = self.market.read(cx);
                    let g = m.geo_c.get();
                    let p = m.geo_p.get();
                    (g, p)
                };
                let (x0, y0) =
                    (b.0.x.min(if b.1.w > 0.0 { b.1.x } else { b.0.x }), b.0.y.min(b.1.y));
                let x1 = (b.0.x + b.0.w + 62.0).max(b.1.x + b.1.w + 58.0);
                let y1 = (b.0.y + b.0.h + 60.0).max(b.1.y + b.1.h);
                self.snapshot(Some((x0, y0, x1 - x0, y1 - y0)), w, cx);
            }
            "exportWatchCsv" => {
                let h = self.hub.read(cx);
                let mut csv = String::from("symbol,last,change,volume\n");
                for s in h.list_symbols() {
                    if let Some(q) = h.world.quote(&s) {
                        csv.push_str(&format!("{s},{:.2},{:.4},{:.0}\n", q.px, q.chg(), q.volume));
                    }
                }
                let path = crate::prefs::dir()
                    .join("exports")
                    .join(format!("watchlist-{}.csv", cal::iso(cal::ny_day(nt_data::now()))));
                let ok =
                    std::fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new(".")))
                        .and_then(|()| std::fs::write(&path, csv))
                        .is_ok();
                self.toasts.update(cx, |t, cx| {
                    t.push(
                        if ok { "Exported" } else { "Export failed" },
                        path.display().to_string(),
                        if ok { ToastKind::Ok } else { ToastKind::Warn },
                        cx,
                    )
                });
            }
            "splash" | "about" => crate::splash_window(cx, true, None),
            "frameTimes" => self.hub.update(cx, |h, cx| {
                h.prefs.frame_times = !h.prefs.frame_times;
                h.save();
                cx.notify();
            }),
            "whatsNew" | "feedback" | "manual" => self.open_place(id, w, cx),
            // M6.4: the fund (Stripe Payment Links); Norsty is free and open, donations keep it so.
            "support" => {
                let _ = std::process::Command::new("/usr/bin/open")
                    .arg("https://norsty.org/fund/")
                    .spawn();
            }
            other => {
                if places::known(other) {
                    // Toggle: the same key closes the window when it is on top.
                    let wkey = places::window_key(other, None);
                    if self.desk.read(cx).top().is_some_and(|k| k.as_ref() == wkey) {
                        self.desk.update(cx, |d, cx| d.close(&wkey, cx));
                    } else {
                        self.open_place(other, w, cx);
                    }
                } else {
                    self.toasts.update(cx, |t, cx| {
                        t.push("Command", other.to_string(), ToastKind::Info, cx)
                    });
                }
            }
        }
        cx.notify();
    }

    fn show_menu(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        entries: Vec<Entry>,
        width: f32,
        f: PickCb,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = cx.new(|cx| {
            let mut m = Menu::new(entries, cx);
            m.width = width;
            m
        });
        let mut f = Some(f);
        let sub = cx.subscribe_in(&menu, w, move |s: &mut Shell, _, e: &MenuEvent, w, cx| {
            s.ctx_menu = None;
            s.focus_market(w, cx);
            if let MenuEvent::Pick(id) = e
                && let Some(f) = f.take()
            {
                let id = id.to_string();
                w.defer(cx, move |w, cx| f(&id, w, cx));
            }
            cx.notify();
        });
        w.focus(&menu.focus_handle(cx), cx);
        self.ctx_menu = Some((menu, at, sub));
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    fn show_prompt(
        &mut self,
        title: String,
        body: String,
        initial: String,
        ok: String,
        f: TextCb,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let mut i = TextInput::new(cx, "name");
            i.set_text(initial, cx);
            i
        });
        let sub = cx.subscribe_in(&input, w, |s: &mut Shell, _, e: &InputEvent, w, cx| match e {
            InputEvent::Submit(_) => s.prompt_ok(w, cx),
            InputEvent::Cancel => {
                s.prompt = None;
                s.focus_market(w, cx);
                cx.notify();
            }
            _ => {}
        });
        w.focus(&input.focus_handle(cx), cx);
        self.prompt = Some(Prompt {
            title: title.into(),
            body: body.into(),
            ok: ok.into(),
            input,
            cb: Some(f),
            _sub: sub,
        });
        cx.notify();
    }

    fn prompt_ok(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut p) = self.prompt.take() else { return };
        let text = p.input.read(cx).text().trim().to_string();
        if text.is_empty() {
            self.prompt = Some(p);
            return;
        }
        if let Some(f) = p.cb.take() {
            w.defer(cx, move |w, cx| f(text, w, cx));
        }
        self.focus_market(w, cx);
        cx.notify();
    }

    fn prompt_el(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.prompt.as_ref()?;
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .when(!p.body.is_empty(), |d| d.child(t::body(p.body.clone(), 12.0, t::text_a(0.8))))
            .child(p.input.clone());
        let buttons = vec![
            btn("prompt-cancel", "Cancel")
                .kbd("Esc")
                .on_click(cx.listener(|s, _, w, cx| {
                    s.prompt = None;
                    s.focus_market(w, cx);
                    cx.notify();
                }))
                .into_any_element(),
            btn("prompt-ok", p.ok.clone())
                .kbd("↩")
                .primary()
                .on_click(cx.listener(|s, _, w, cx| s.prompt_ok(w, cx)))
                .into_any_element(),
        ];
        Some(
            div()
                .key_context("Modal")
                .child(modal("prompt", p.title.clone(), 380.0, body, buttons))
                .absolute()
                .size_full()
                .into_any_element(),
        )
    }

    fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.hints.is_some() {
            self.hints = None;
        } else if self.ctx_menu.is_some() {
            self.ctx_menu = None;
        } else if self.prompt.is_some() {
            self.prompt = None;
        } else if self.modal.is_some() {
            self.confirm_cb = None;
            self.modal = None;
            self.modal_input = None;
        } else if self.palette.is_some() {
            self.palette = None;
        } else if self.hotkeys {
            self.hotkeys = false;
        } else if self.mvp_open {
            self.mvp_open = false;
        } else if self.balance_open {
            self.balance_open = false;
        } else if !self.notices.is_empty() {
            self.notices.clear();
        } else {
            self.desk.update(cx, |d, cx| d.close_top(cx));
        }
        self.focus_market(w, cx);
    }

    fn cycle_region(&mut self, d: isize, w: &mut Window, cx: &mut Context<Self>) {
        // Regions: the chart and the top window.
        self.region = (self.region as isize + d).rem_euclid(3) as usize;
        match self.region {
            0 => {
                self.region = 1;
                self.focus_market(w, cx);
            }
            2 => {
                if let Some(k) = self.desk.read(cx).top() {
                    self.desk.update(cx, |dd, cx| dd.raise(&k, cx));
                    w.focus(&self.focus, cx);
                } else {
                    self.region = 1;
                    self.focus_market(w, cx);
                }
            }
            _ => self.focus_market(w, cx),
        }
    }

    /// Run a command by a name that comes from outside (the control port); false when no
    /// such command exists.
    pub fn run_dyn(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(c) = crate::cmds::by_id(id) else { return false };
        self.run(c.id, w, cx);
        true
    }

    pub fn set_symbol(&mut self, sym: &str, cx: &mut Context<Self>) {
        self.hub.update(cx, |h, cx| h.set_symbol(sym, cx));
    }

    /// What the control port reports: enough to find things on screen and check results.
    pub fn control_state(&mut self, w: &mut Window, cx: &mut Context<Self>) -> serde_json::Value {
        use serde_json::json;
        let h = self.hub.read(cx);
        let wv = &h.world;
        let m = self.market.read(cx);
        let gc = m.geo_c.get();
        let gp = m.geo_p.get();
        let levels: Vec<serde_json::Value> = m
            .levels_now
            .iter()
            .map(|l| json!({"price": l.price, "label": l.label, "tap": format!("{:?}", l.tap)}))
            .collect();
        let hits = |v: &std::rc::Rc<std::cell::RefCell<Vec<nt_charts::LevelHit>>>| -> Vec<serde_json::Value> { v.borrow().iter().map(|x| json!({"x": x.x, "y": x.y, "w": x.w, "h": x.h, "level": x.idx})).collect() };
        let wins: Vec<serde_json::Value> = self.desk.read(cx).wins.iter().map(|d| json!({"key": d.key.to_string(), "title": d.title.to_string(), "x": d.rect.x, "y": d.rect.y, "w": d.rect.w, "h": d.rect.h, "z": d.z})).collect();
        let b = w.bounds();
        let desk_o = self.desk.read(cx).area_origin();
        json!({
            "window": {"w": f32::from(b.size.width), "h": f32::from(b.size.height)},
            "symbol": h.symbol,
            "section": self.section.key(),
            "list": wv.lists.get(h.list).map(|l| l.name.clone()),
            "mode": m.mode.key(),
            "tf": m.tf.label(),
            "candles": {"x": gc.x, "y": gc.y, "w": gc.w, "h": gc.h, "lo": gc.lo, "hi": gc.hi, "start": m.cv.start, "span": m.cv.span},
            "pnf": {"x": gp.x, "y": gp.y, "w": gp.w, "h": gp.h, "cell": gp.cell, "cols": gp.ncols, "start": m.pv.start, "span": m.pv.span},
            "levels": levels,
            "level_tags_candles": hits(&m.hits_c),
            "level_tags_pnf": hits(&m.hits_p),
            "bottom_tab": m.bottom_tab,
            "windows": wins,
            "desk_origin": {"x": desk_o.0, "y": desk_o.1},
            "balance": self.balance_open,
            "palette": self.palette.is_some(),
            "positions": wv.positions.len(),
            "orders": wv.orders.len(),
        })
    }

    /// A PNG of the window (or a part of it) into ~/.norsty/shots.
    pub fn snapshot(
        &mut self,
        part: Option<(f32, f32, f32, f32)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let b = w.bounds();
        let (bx, by) = (f32::from(b.origin.x), f32::from(b.origin.y));
        let r = part.map_or(
            (bx, by, f32::from(b.size.width), f32::from(b.size.height)),
            |(x, y, ww, hh)| (bx + x, by + y, ww, hh),
        );
        let path = crate::prefs::dir().join("shots").join(format!("norsty-{}.png", nt_data::now()));
        let _ = std::fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new(".")));
        let ok = nt_mac::capture(r, &path.to_string_lossy());
        self.toasts.update(cx, |t, cx| {
            t.push(
                if ok { "Saved" } else { "Snapshot failed" },
                path.display().to_string(),
                if ok { ToastKind::Ok } else { ToastKind::Warn },
                cx,
            )
        });
    }

    /// The kill switch: `norsty halt --all` (every account's order path refuses new
    /// orders; the autonomous mode stops at its next look), or `norsty resume --all`.
    fn halt(&mut self, on: bool, cx: &mut Context<Self>) {
        let mut command = crate::hub::norsty(crate::hub::Store::Market);
        if on {
            command.args(["halt", "--all", "--reason", "the kill switch in the Terminal"]);
        } else {
            command.args(["resume", "--all", "--typed", "RESUME ALL"]);
        }
        let result = match command.output() {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_owned()),
            Err(e) => Err(e.to_string()),
        };
        match result {
            Ok(()) => {
                self.halted = on;
                if on {
                    self.kill_wave = Some(Instant::now());
                }
                self.toasts.update(cx, |t, cx| {
                    t.push(
                        if on { "Halted" } else { "Resumed" },
                        if on { "no new order goes out" } else { "orders allowed again" },
                        if on { ToastKind::Important } else { ToastKind::Warn },
                        cx,
                    )
                });
            }
            Err(e) => self.toasts.update(cx, |t, cx| {
                t.push("The kill switch did not take", e, ToastKind::Important, cx)
            }),
        }
    }

    fn modal_ok(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.modal.take() else { return };
        if let Some(word) = m.word {
            let typed = self
                .modal_input
                .as_ref()
                .map(|(i, _)| i.read(cx).text().to_string())
                .unwrap_or_default();
            if typed.trim() != word {
                if let Some((i, _)) = &self.modal_input {
                    i.update(cx, |i, cx| {
                        i.error = Some(format!("type {word}").into());
                        cx.notify();
                    });
                }
                self.modal = Some(m);
                return;
            }
        }
        self.modal_input = None;
        match m.action {
            ModalAction::Kill => {
                self.hub.update(cx, |h, _| h.log_cmd("kill"));
                self.halt(true, cx);
            }
            ModalAction::Quit => cx.quit(),
            ModalAction::None => {
                if let Some(f) = self.confirm_cb.take() {
                    w.defer(cx, move |w, cx| f(w, cx));
                }
            }
        }
        self.focus_market(w, cx);
        cx.notify();
    }

    fn ensure_modal_input(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let needs = self.modal.as_ref().is_some_and(|m| m.word.is_some());
        if needs && self.modal_input.is_none() {
            let i = cx.new(|cx| TextInput::new(cx, "type the word"));
            let sub = cx.subscribe_in(&i, w, |s: &mut Shell, _, e: &InputEvent, w, cx| match e {
                InputEvent::Submit(_) => s.modal_ok(w, cx),
                InputEvent::Cancel => {
                    s.modal = None;
                    s.modal_input = None;
                    s.focus_market(w, cx);
                    cx.notify();
                }
                _ => {}
            });
            w.focus(&i.focus_handle(cx), cx);
            self.modal_input = Some((i, sub));
        }
    }

    /// The balance popover: the paper account as Alpaca reports it.
    fn balance_pop(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.read(cx);
        let wv = &h.world;
        let a = wv.account();
        let acct = wv.acct.clone().unwrap_or_default();
        let longs = wv.positions.iter().filter(|p| p.qty > 0).count();
        let shorts = wv.positions.len() - longs;
        let orders = wv.orders.iter().filter(|o| o.status == OrderStatus::Working).count();
        let row = |k: &str, v: String, c: gpui::Hsla| {
            div()
                .flex()
                .py(px(2.))
                .child(div().flex_1().child(t::body(k.to_string(), 11.5, t::text_a(0.7))))
                .child(num(v, 11.5, c))
        };
        let x = w.viewport_size().width - px(420.);
        let panel = div()
            .id("balance-pop")
            .w(px(300.))
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .bg(t::bg1())
            .border_1()
            .border_color(t::alpha(t::acc(), 0.5))
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.balance_open = false;
                cx.notify();
            }))
            .child(cap(
                format!(
                    "ALPACA PAPER · {}",
                    if acct.number.is_empty() { "—".into() } else { acct.number }
                ),
                9.0,
                t::acc_hi(),
            ))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(10.))
                    .child(num(t::money(a.equity, false), 22.0, t::text()))
                    .child(num(
                        format!("{} today", t::money(a.day_pl, true)),
                        12.0,
                        t::updown(a.day_pl),
                    )),
            )
            .child(row("Open P&L", t::money(a.open_pl, true), t::updown(a.open_pl)))
            .child(row("Cash", t::money(a.cash, false), t::text()))
            .child(row("Buying power", t::money(a.buying_power, false), t::text()))
            .child(row("Gross exposure", t::money(a.gross, false), t::text()))
            .child(row(
                "Positions",
                format!("{} · {longs} long · {shorts} short", wv.positions.len()),
                t::text(),
            ))
            .child(row("Open orders", orders.to_string(), t::text()))
            .child(row(
                "Account",
                if acct.status.is_empty() { "—".into() } else { acct.status.to_lowercase() },
                t::dim(),
            ))
            .child(t::body(
                "Orders come only from the strategies you start; the Terminal sends none.",
                10.5,
                t::faint(),
            ));
        deferred(anchored().position(point(x, px(48.))).snap_to_window().child(panel))
            .with_priority(3)
            .into_any_element()
    }

    // ── header ──────────────────────────────────────────────────────────────

    /// The title strip: the sections on the left (after the window's buttons); on the right
    /// the paper account's balance, Settings and the bell. Empty space moves the window, a
    /// double click zooms it.
    /// The MVP chip (stage D): an orange border where the time controls were; a click opens
    /// the window that says what the app is showing.
    fn mvp_chip(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("mvp-chip")
            .flex()
            .items_center()
            .px(px(10.))
            .py(px(3.))
            .ml(px(10.))
            .border_1()
            .border_color(t::mvp())
            .bg(t::alpha(t::mvp(), if self.mvp_open { 0.22 } else { 0.08 }))
            .hover(|d| d.bg(t::alpha(t::mvp(), 0.18)))
            .cursor_pointer()
            .child(num("MVP", 10.5, t::mvp()))
            .on_click(cx.listener(|s, _, _, cx| {
                s.mvp_open = !s.mvp_open;
                cx.notify();
            }))
            .into_any_element()
    }

    /// The MVP window: the project is an MVP, what is synthetic, what the agents are, and
    /// the way to the user's own Alpaca paper (data only).
    fn mvp_window(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let own = crate::hub::own_alpaca();
        let para = |s: &'static str| t::body(s, 12.5, t::text_a(0.86));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(para("Norsty is an MVP: a Point & Figure terminal where agents research, write strategies in a small Lisp on P&F and trade them on paper."))
            .child(if own {
                para("The market and the companies show your own Alpaca paper data. Lab and Agents still show the recorded demo run: the app carries no model.")
            } else {
                para("Everything you see is a demo for a first look. The fifty companies are real names with synthetic prices, made by a seeded model; their profiles and reports are real, from SEC EDGAR. Today's session is played live from prepared minutes and starts again at its end.")
            })
            .child(para("The agents replay a recorded run: a local model read the charts, wrote the programs you see in Lab, and the gates and the shadow judged them. Positions and orders come from an emulated broker; no order goes anywhere."))
            .child(para("Not financial advice. Paper trading only."));
        let action = if own {
            btn("mvp-demo", "Back to the demo market").on_click(
                cx.listener(|s, _, _, cx| s.hub.update(cx, |h, cx| h.use_own_alpaca(false, cx))),
            )
        } else {
            btn("mvp-connect", "Connect your own Alpaca paper").primary().on_click(cx.listener(
                |s, _, w, cx| {
                    s.mvp_open = false;
                    s.open_place("settings", w, cx);
                },
            ))
        };
        nt_kit::overlay::modal(
            "mvp-window",
            "Norsty · MVP",
            560.0,
            body,
            vec![
                btn("mvp-close", "Close")
                    .kbd("Esc")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.mvp_open = false;
                        cx.notify();
                    }))
                    .into_any_element(),
                action.into_any_element(),
            ],
        )
        .into_any_element()
    }

    fn header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.read(cx);
        let wv = &h.world;
        let (eq, dpl) = (wv.equity(), wv.day_pl());
        let bp = wv.account().buying_power;
        let npos = wv.positions.len();
        let unread = wv.unread();
        let has_acct = wv.acct.is_some();
        let open: Vec<String> = self.desk.read(cx).keys().iter().map(|k| k.to_string()).collect();
        let is_open = |k: &str| open.iter().any(|o| o == k);
        let tabs = self.section_tabs(cx);
        div()
            .h(px(46.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .pl(px(84.))
            .pr(px(12.))
            .gap(px(8.))
            .border_b_1()
            .border_color(t::c(0.12))
            .child(tabs)
            .child(self.mvp_chip(cx))
            .child(div().flex_1().h_full().on_mouse_down(MouseButton::Left, |e, w, _| {
                if e.click_count == 2 {
                    w.zoom_window();
                } else {
                    w.start_window_move();
                }
            }))
            .child(
                div()
                    .id("balance")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(3.))
                    .border_1()
                    .border_color(if self.balance_open {
                        t::alpha(t::acc(), 0.6)
                    } else {
                        t::c(0.22)
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(t::c(0.08)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.balance_open = !s.balance_open;
                        cx.notify();
                    }))
                    .child(div().px(px(4.)).bg(t::alpha(t::acc(), 0.2)).child(cap(
                        "PAPER",
                        8.0,
                        t::acc(),
                    )))
                    .child(num(if has_acct { kshort(eq) } else { "—".into() }, 12.0, t::text()))
                    .child(num(
                        if has_acct { t::money(dpl, true) } else { String::new() },
                        11.0,
                        t::updown(dpl),
                    ))
                    .child(num(
                        format!("BP {}", if has_acct { kshort(bp) } else { "—".into() }),
                        9.5,
                        t::dim(),
                    ))
                    .child(num(format!("{npos} pos."), 9.5, t::dim())),
            )
            .child(div().w(px(4.)))
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .id("settings")
                            .size(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .when(is_open("settings"), |d| d.bg(t::alpha(t::acc(), 0.16)))
                            .hover(|s| s.bg(t::c(0.08)))
                            .child(icon(
                                Icon::Gear,
                                15.0,
                                if is_open("settings") { t::acc_hi() } else { t::dim() },
                            ))
                            .tooltip(|w, cx| {
                                nt_kit::overlay::tooltip_view("Settings  ⌘,".into(), w, cx)
                            })
                            .on_click(cx.listener(|s, _, w, cx| s.run("settings", w, cx))),
                    )
                    .child(nt_kit::hints::mark("settings")),
            )
            .child(
                div()
                    .id("bell")
                    .relative()
                    .child(
                        icon_btn(
                            "bell-btn",
                            Icon::Bell,
                            if unread > 0 { t::acc_hi() } else { t::dim() },
                        )
                        .on_click(cx.listener(|s, _, w, cx| s.run("notices", w, cx))),
                    )
                    .when(unread > 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(-4.))
                                .right(px(-6.))
                                .px(px(3.))
                                .bg(t::alert())
                                .child(num(unread.to_string(), 8.5, t::bg0())),
                        )
                    }),
            )
            .into_any_element()
    }

    // ── status line ─────────────────────────────────────────────────────────

    /// The status line: New York's clock and session; the Alpaca link (the paper account and
    /// the stream); the account's day, positions and orders;
    /// on the right the agents, the kill switch and the app's icon
    /// (the splash).
    fn status(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.read(cx);
        let wv = &h.world;
        let now = nt_data::now();
        let sess = cal::session(now);
        let (hh, mm, ss) = t::ny_hms(now);
        let fps = self.frames.len();
        let show_fps = h.prefs.frame_times;
        let (alpaca_c, alpaca_text) = match (&h.alpaca, wv.stream.0.as_str()) {
            (_, "live") if wv.demo => {
                (t::mvp(), format!("synthetic session · {}/30", wv.realtime.len()))
            }
            (None, _) => (t::faint(), "connecting…".to_string()),
            (Some(v), _) if v["keys"] == false => {
                (t::alert(), "no login · Settings → Alpaca".to_string())
            }
            (Some(v), _) if v["ok"] != true => {
                (t::down_c(), v["error"].as_str().unwrap_or("no answer").chars().take(40).collect())
            }
            (Some(_), "live") => (t::up_c(), format!("stream live · {}/30", wv.realtime.len())),
            (Some(_), "") => (t::acc(), "paper ok · stream starting".to_string()),
            (Some(_), st) => (
                t::alert(),
                format!(
                    "paper ok · stream {st} {}",
                    wv.stream.1.chars().take(48).collect::<String>()
                ),
            ),
        };
        let day = wv.day_pl();
        let (np, no) = (
            wv.positions.len(),
            wv.orders.iter().filter(|o| o.status == OrderStatus::Working).count(),
        );
        let has_acct = wv.acct.is_some();
        // The agents running now against all the kinds the runtime knows.
        let agents_on = h.agents.iter().filter(|a| a.active()).count();
        let agents_n = h.agents.len();
        let halted = self.halted || wv.killed;
        let (phase, pc, next, left) = match sess {
            cal::Session::Regular => {
                let close = if cal::is_early(cal::ny_day(now)) { 13 * 60 } else { 16 * 60 };
                ("OPEN", t::up_c(), "close", (close - cal::ny_minute(now)) * 60 - ss)
            }
            cal::Session::Pre => {
                ("PRE-MARKET", t::acc(), "open", (570 - cal::ny_minute(now)) * 60 - ss)
            }
            cal::Session::Post => {
                ("AFTER HOURS", t::acc(), "close", (20 * 60 - cal::ny_minute(now)) * 60 - ss)
            }
            _ => (
                "CLOSED",
                t::dim(),
                "pre",
                ((24 * 60 - cal::ny_minute(now) + 4 * 60) % (24 * 60)) * 60 - ss,
            ),
        };
        let open_now = sess == cal::Session::Regular;
        let dot = |c: gpui::Hsla, glow: bool| {
            div().size(px(7.)).rounded_full().bg(c).when(glow, |d| {
                d.shadow(vec![gpui::BoxShadow {
                    color: t::alpha(c, 0.6),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(5.),
                    spread_radius: px(0.),
                    inset: false,
                }])
            })
        };
        let part = |id: &'static str| {
            div()
                .id(id)
                .h_full()
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .border_l_1()
                .border_color(t::c(0.06))
        };
        let icon_img =
            std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, APP_ICON.to_vec()));
        div()
            .h(px(30.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .pl(px(4.))
            .bg(t::bg0())
            .border_t_1()
            .border_color(if halted { t::alpha(t::alert(), 0.8) } else { t::c(0.12) })
            .child(
                part("clock")
                    .cursor_pointer()
                    .hover(|d| d.bg(t::c(0.06)))
                    .tooltip(|w, cx| {
                        nt_kit::overlay::tooltip_view(
                            "New York time: the sessions of the day".into(),
                            w,
                            cx,
                        )
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.run("session", w, cx)))
                    .child(cap("NY", 9.0, t::dim()))
                    .child(num(format!("{hh:02}:{mm:02}:{ss:02}"), 11.5, t::text()))
                    .child(dot(pc, open_now))
                    .child(cap(phase, 9.0, pc))
                    .child(num(format!("{next} {}", fmt_left(left)), 10.5, t::dim())),
            )
            .child(
                part("st-alpaca")
                    .cursor_pointer()
                    .tooltip(|w, cx| {
                        nt_kit::overlay::tooltip_view(
                            "Alpaca: the paper account and the market data stream · Data".into(),
                            w,
                            cx,
                        )
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.run("data", w, cx)))
                    .child(dot(alpaca_c, alpaca_c == t::up_c()))
                    .child(cap(if wv.demo { "DEMO" } else { "ALPACA PAPER" }, 9.0, t::text_a(0.8)))
                    .child(num(alpaca_text, 10.5, t::dim())),
            )
            .child(
                part("st-account")
                    .cursor_pointer()
                    .on_click(cx.listener(|s, _, w, cx| s.run("book", w, cx)))
                    .child(cap("DAY", 9.0, t::dim()))
                    .child(num(
                        if has_acct { t::money(day, true) } else { "—".into() },
                        11.0,
                        t::updown(day),
                    ))
                    .child(num(format!("{np} positions · {no} orders"), 10.5, t::text_a(0.7))),
            )
            .child(div().flex_1())
            .when(show_fps, |d| {
                d.child(part("fps").child(num(format!("{fps} fps"), 10.0, t::faint())))
            })
            .child(
                part("st-agents")
                    .cursor_pointer()
                    .on_click(cx.listener(|s, _, w, cx| s.run("agents", w, cx)))
                    .tooltip(|w, cx| {
                        nt_kit::overlay::tooltip_view("Agents: active of all".into(), w, cx)
                    })
                    .child(dot(if agents_on > 0 { t::up_c() } else { t::faint() }, agents_on > 0))
                    .child(cap("AGENTS", 9.0, t::dim()))
                    .child(num(format!("{agents_on} active / {agents_n}"), 10.5, t::text_a(0.8))),
            )
            .child(
                part("st-halt").child(
                    // As the DEBUG chip, in white; red only once halted.
                    div()
                        .id("st-halt-btn")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(2.))
                        .cursor_pointer()
                        .border_1()
                        .border_color(if halted { t::alert() } else { t::text_a(0.7) })
                        .when(halted, |d| d.bg(t::alert()))
                        .hover(|d| d.opacity(0.85))
                        .tooltip(move |w, cx| {
                            nt_kit::overlay::tooltip_view(
                                if halted {
                                    "Halted: click to resume the paper account's orders"
                                } else {
                                    "Kill switch: stop the strategies' orders (⌘⇧Esc)"
                                }
                                .into(),
                                w,
                                cx,
                            )
                        })
                        .child(icon(Icon::Kill, 10.0, if halted { t::bg0() } else { t::text() }))
                        .child(cap(
                            if halted { "HALTED · RESUME" } else { "HALT" },
                            9.0,
                            if halted { t::bg0() } else { t::text() },
                        ))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if halted {
                                s.halt(false, cx);
                            } else {
                                s.run("kill", w, cx);
                            }
                        })),
                ),
            )
            .child(
                part("about")
                    .cursor_pointer()
                    .tooltip(|w, cx| nt_kit::overlay::tooltip_view("Norsty Terminal".into(), w, cx))
                    .on_click(cx.listener(|s, _, w, cx| s.run("splash", w, cx)))
                    .child(gpui::img(icon_img).w(px(11.)).h(px(12.))),
            )
            .into_any_element()
    }

    /// The pop-ups of the paper account at the top right; a click opens the Market on the
    /// symbol. Each goes after twelve seconds.
    fn notices_el(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.notices.retain(|n| n.at.elapsed() < Duration::from_secs(12));
        if self.notices.is_empty() {
            return None;
        }
        w.request_animation_frame();
        Some(
            div()
                .absolute()
                .top(px(54.))
                .right(px(14.))
                .w(px(340.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .children(self.notices.iter().enumerate().map(|(i, n)| {
                    let sym = n.symbol.clone();
                    let c = match n.good {
                        Some(true) => t::up_c(),
                        Some(false) => t::down_c(),
                        None => t::acc_hi(),
                    };
                    div()
                        .id(("notice", i))
                        .occlude()
                        .p(px(10.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .bg(t::bg1())
                        .border_1()
                        .border_color(t::alpha(c, 0.7))
                        .shadow_lg()
                        .cursor_pointer()
                        .hover(|d| d.bg(t::c(0.08)))
                        .child(cap(n.title.clone(), 10.5, c))
                        .child(t::body(n.body.clone(), 11.0, t::text_a(0.8)))
                        .child(num("click: the chart", 9.0, t::faint()))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.notices.retain(|x| x.symbol != sym);
                            s.hub.update(cx, |h, cx| h.set_symbol(&sym, cx));
                            s.set_section(Section::Research, w, cx);
                        }))
                }))
                .into_any_element(),
        )
    }

    // ── overlays ────────────────────────────────────────────────────────────

    fn hotkeys_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let overrides = self.hub.read(cx).prefs.hotkeys.clone();
        let mut groups: Vec<(&str, Vec<(String, String)>)> = Vec::new();
        for c in cmds::CMDS {
            let k = overrides.get(c.id).cloned().unwrap_or_else(|| c.key.to_string());
            if k.is_empty() {
                continue;
            }
            let entry = (key_label(&k), c.label.replace("{symbol}", "symbol"));
            if let Some(g) = groups.iter_mut().find(|g| g.0 == c.group) {
                g.1.push(entry);
            } else {
                groups.push((c.group, vec![entry]));
            }
        }
        groups.push((
            "Lists and tables",
            vec![
                ("J / K".into(), "row down / up".into()),
                ("G G / ⇧G".into(), "first / last".into()),
                ("⌃D / ⌃U".into(), "half a page".into()),
                ("/".into(), "search".into()),
                ("↩".into(), "open".into()),
                ("Space".into(), "mark".into()),
                ("Y".into(), "copy the row".into()),
                ("S".into(), "sort by the next column".into()),
            ],
        ));
        groups.push((
            "Everywhere",
            vec![
                ("F / ⇧F".into(), "hint mode".into()),
                (":".into(), "command line".into()),
                ("Esc".into(), "close the top thing".into()),
                ("⌃W H / L".into(), "focus region".into()),
            ],
        ));
        modal(
            "hotkeys-overlay",
            "Hotkeys",
            980.0,
            div().flex().flex_wrap().gap(px(18.)).children(groups.into_iter().map(|(g, v)| {
                div()
                    .w(px(290.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(cap(g.to_uppercase(), 10.0, t::acc_hi()))
                    .children(v.into_iter().map(|(k, l)| {
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(div().w(px(84.)).child(num(k, 10.5, t::text())))
                            .child(t::body(l, 10.5, t::text_a(0.7)))
                    }))
            })),
            vec![
                btn("hk-close", "Close")
                    .kbd("Esc")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.hotkeys = false;
                        cx.notify();
                    }))
                    .into_any_element(),
            ],
        )
        .into_any_element()
    }

    fn modal_el(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.ensure_modal_input(w, cx);
        let m = self.modal.as_ref()?;
        let input = self.modal_input.as_ref().map(|(i, _)| i.clone());
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(t::body(m.body.clone(), 12.5, t::text_a(0.86)))
            .children(m.extra.clone())
            .when_some(m.word, |d, wd| d.child(cap(format!("TYPE {wd}"), 9.5, t::faint())))
            .children(input);
        let mut ok = btn("modal-ok", m.ok.clone())
            .kbd("↩")
            .on_click(cx.listener(|s, _, w, cx| s.modal_ok(w, cx)));
        ok = if m.danger { ok.danger().active(true) } else { ok.primary() };
        let mut buttons = vec![
            btn("modal-cancel", "Cancel")
                .kbd("Esc")
                .on_click(cx.listener(|s, _, w, cx| {
                    s.modal = None;
                    s.confirm_cb = None;
                    s.modal_input = None;
                    s.focus_market(w, cx);
                    cx.notify();
                }))
                .into_any_element(),
        ];
        if matches!(m.action, ModalAction::Quit) {
            buttons.push(
                btn("modal-hide", "Hide in the menu bar")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.modal = None;
                        cx.hide();
                    }))
                    .into_any_element(),
            );
        }
        buttons.push(ok.into_any_element());
        Some(
            div()
                .key_context("Modal")
                .child(modal("modal", m.title.clone(), 520.0, body, buttons))
                .absolute()
                .size_full()
                .into_any_element(),
        )
    }

    /// Hint mode: letters over everything that registered itself last frame.
    fn hints_el(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let typed = self.hints.clone()?;
        let labels = nt_kit::hints::labels(self.hint_targets.len());
        Some(
            div()
                .absolute()
                .size_full()
                .occlude()
                .bg(t::alpha(t::bg0(), 0.3))
                .children(
                    self.hint_targets
                        .iter()
                        .zip(labels)
                        .filter(|(_, l)| l.starts_with(&typed))
                        .map(|((b, _), label)| {
                            div()
                                .absolute()
                                .left(b.origin.x)
                                .top(b.origin.y)
                                .px(px(3.))
                                .bg(t::acc_hi())
                                .border_1()
                                .border_color(t::bg0())
                                .child(num(label.to_uppercase(), 10.5, t::bg0()))
                        }),
                )
                .child(div().absolute().bottom(px(40.)).left(relative(0.45)).child(cap(
                    format!("HINTS · {typed}_ · ESC"),
                    11.0,
                    t::acc_hi(),
                )))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, _, cx| {
                        s.hints = None;
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
    }

    fn on_hint_key(&mut self, e: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(typed) = self.hints.as_mut() else { return };
        let k = e.keystroke.key.clone();
        if k == "escape" {
            self.hints = None;
        } else if k.len() == 1 {
            typed.push_str(&k);
            let t2 = typed.clone();
            let labels = nt_kit::hints::labels(self.hint_targets.len());
            if let Some(i) = labels.iter().position(|l| *l == t2) {
                self.hints = None;
                let action = self.hint_targets[i].1.to_string();
                if let Some(sym) = action.strip_prefix("sym:") {
                    let sym = sym.to_string();
                    self.hub.update(cx, |h, cx| h.set_symbol(&sym, cx));
                } else if let Some(c) = cmds::by_id(&action) {
                    self.run(c.id, w, cx);
                } else {
                    self.run_line(&action, w, cx);
                }
            } else if !labels.iter().any(|l| l.starts_with(&t2)) {
                self.hints = None;
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
}

/// Money in short: 157.0k, 1.20M.
fn kshort(v: f64) -> String {
    if v.abs() >= 1e6 {
        format!("{:.2}M", v / 1e6)
    } else if v.abs() >= 1e3 {
        format!("{:.1}k", v / 1e3)
    } else {
        format!("{v:.0}")
    }
}

fn fmt_left(secs: i64) -> String {
    let s = secs.max(0);
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// The app's icon, white, for the status line (the tray's glyph).
const APP_ICON: &[u8] = include_bytes!("../../assets/tray/tray_36.png");

impl Render for Shell {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        nt_kit::diag::frame();
        let _timed = nt_kit::diag::span("shell");
        self.hint_targets = nt_kit::hints::take();
        let now = Instant::now();
        self.frames.push(now);
        self.frames.retain(|t| now.duration_since(*t) < Duration::from_secs(1));
        // --shot: open the page, wait for it to settle, capture the window, quit.
        if let Some(path) = self.start.shot.clone()
            && !self.shot_done
            && self.started.elapsed()
                > Duration::from_millis(
                    std::env::var("NORSTY_SHOT_WAIT")
                        .ok()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(2500),
                )
        {
            self.shot_done = true;
            let b = w.bounds();
            let r = (
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            );
            w.defer(cx, move |_, cx| {
                nt_mac::capture(r, &path);
                cx.quit();
            });
        }
        if self.start.shot.is_some() && !self.shot_done {
            cx.on_next_frame(w, |_, _, cx| cx.notify());
        }
        let wave = self.kill_wave.filter(|t0| t0.elapsed() < Duration::from_millis(900));
        if wave.is_some() {
            cx.on_next_frame(w, |_, _, cx| cx.notify());
        }
        let centre: AnyElement = match self.section {
            Section::Research => div().size_full().child(self.market.clone()).into_any_element(),
            Section::Agents => {
                let view = match &self.agents_page {
                    Some(v) => v.clone(),
                    None => {
                        let v: AnyView =
                            cx.new(|cx| places::page::Page::new("agents", None, cx)).into();
                        self.agents_page = Some(v.clone());
                        v
                    }
                };
                div().size_full().flex().flex_col().child(view).into_any_element()
            }
        };
        let palette = self.palette.as_ref().map(|(p, _)| p.clone());
        let modal = self.modal_el(w, cx);
        let hotkeys = self.hotkeys.then(|| self.hotkeys_overlay(cx));
        let hints = self.hints_el(cx);
        let balance = self.balance_open.then(|| self.balance_pop(w, cx));
        let mvp = self.mvp_open.then(|| self.mvp_window(cx));
        let ctx_menu = self.ctx_menu.as_ref().map(|(m, at, _)| {
            deferred(anchored().position(*at).snap_to_window().child(m.clone()))
                .with_priority(4)
                .into_any_element()
        });
        let prompt = self.prompt_el(cx);
        let header = self.header(cx);
        let status = self.status(cx);
        let notices = self.notices_el(w, cx);
        div()
            .id("shell")
            .key_context("Desk")
            .track_focus(&self.focus)
            .on_action(cx.listener(|s, a: &Run, w, cx| s.run(a.0, w, cx)))
            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                if s.hints.is_some() {
                    s.on_hint_key(e, w, cx);
                }
            }))
            .capture_any_mouse_down(cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                // ⌥-click is the pixel inspector; any other click puts it away.
                if e.modifiers.alt {
                    if s.inspect.len() == 2 {
                        s.inspect.clear();
                    }
                    s.inspect.push(e.position);
                    cx.notify();
                } else if !s.inspect.is_empty() {
                    s.inspect.clear();
                    cx.notify();
                }
            }))
            .size_full()
            .relative()
            .bg(linear_gradient(
                180.,
                linear_color_stop(t::bg1(), 0.),
                linear_color_stop(t::bg0(), 0.85),
            ))
            .text_color(t::text())
            .font_family(t::COND)
            .flex()
            .flex_col()
            .child(header)
            .child(
                div().flex_1().min_h(px(0.)).flex().child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .relative()
                        .child(div().flex_1().min_h(px(0.)).child(centre))
                        // The desktop's floating windows over the section.
                        .child(
                            div().absolute().top_0().left_0().size_full().child(self.desk.clone()),
                        ),
                ),
            )
            .child(status)
            .when_some(wave, |d, t0| {
                let k = t0.elapsed().as_secs_f32() / 0.9;
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .h_full()
                        .w(relative(k.min(1.0)))
                        .bg(t::alpha(t::alert(), 0.25 * (1.0 - k))),
                )
            })
            .child(div().absolute().top(px(60.)).right(px(14.)).child(self.toasts.clone()))
            .children(notices)
            .children(palette.map(|p| {
                div()
                    .absolute()
                    .size_full()
                    .bg(t::alpha(t::bg0(), 0.45))
                    .flex()
                    .justify_center()
                    .pt(px(90.))
                    .child(p)
                    .into_any_element()
            }))
            .children(hotkeys)
            .children(modal)
            .children(balance)
            .children(mvp)
            .children(ctx_menu)
            .children(prompt)
            .children(hints)
            .children(self.inspector(w))
    }
}

impl Shell {
    /// The pixel inspector (plan 11.15): a crosshair at each ⌥-click with its place in
    /// logical and device pixels, and between two clicks the distance, to check alignment.
    fn inspector(&self, w: &Window) -> Option<AnyElement> {
        if self.inspect.is_empty() {
            return None;
        }
        let scale = w.scale_factor();
        let mut layer = div().absolute().top_0().left_0().size_full();
        for p in &self.inspect {
            let (x, y) = (f32::from(p.x), f32::from(p.y));
            layer = layer
                .child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top_0()
                        .w(px(1.))
                        .h_full()
                        .bg(t::alpha(t::up_c(), 0.8)),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(y))
                        .left_0()
                        .h(px(1.))
                        .w_full()
                        .bg(t::alpha(t::up_c(), 0.8)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(x + 8.))
                        .top(px(y + 8.))
                        .px(px(6.))
                        .py(px(3.))
                        .bg(t::alpha(t::bg0(), 0.92))
                        .border_1()
                        .border_color(t::alpha(t::up_c(), 0.6))
                        .child(num(
                            format!(
                                "x {x:.0} · y {y:.0} · {scale}× = {:.0}, {:.0}",
                                x * scale,
                                y * scale
                            ),
                            10.5,
                            t::text(),
                        )),
                );
        }
        if let [a, b] = self.inspect[..] {
            let (dx, dy) = (f32::from(b.x - a.x), f32::from(b.y - a.y));
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(f32::from(b.x) + 8.))
                    .top(px(f32::from(b.y) + 30.))
                    .px(px(6.))
                    .py(px(3.))
                    .bg(t::alpha(t::bg0(), 0.92))
                    .border_1()
                    .border_color(t::alpha(t::paper(), 0.7))
                    .child(num(format!("Δ {dx:.0} × {dy:.0} px"), 10.5, t::paper())),
            );
        }
        Some(layer.into_any_element())
    }
}

/// Takes files from `norsty view` and a second start over `~/.norsty/app.sock` and opens
/// them in Runs (one window, reused; plan 11.3, 11.16); `{"show": true}` only brings the
/// window forward.
fn lab_socket(w: &mut Window, cx: &mut Context<Shell>) {
    use std::io::BufRead;
    let path = crate::prefs::dir().join("app.sock");
    if std::os::unix::net::UnixStream::connect(&path).is_ok() {
        return;
    }
    if let Some(dir) = path.parent()
        && let Err(e) = std::fs::create_dir_all(dir)
    {
        eprintln!("lab: {}: {e}", dir.display());
        return;
    }
    if path.exists()
        && let Err(e) = std::fs::remove_file(&path)
    {
        eprintln!("lab: {}: {e}", path.display());
    }
    let listener = match std::os::unix::net::UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("lab: {}: {e}", path.display());
            return;
        }
    };
    let (tx, rx) = std::sync::mpsc::channel::<Option<(std::path::PathBuf, bool)>>();
    // `norsty .`: a folder of strategies, flagged by `true`.
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let mut line = String::new();
            if std::io::BufReader::new(s).read_line(&mut line).is_err() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            let got = v["file"]
                .as_str()
                .map(|f| (std::path::PathBuf::from(f), false))
                .or_else(|| v["dir"].as_str().map(|d| (std::path::PathBuf::from(d), true)));
            if (got.is_some() || v["show"] == true) && tx.send(got).is_err() {
                return;
            }
        }
    });
    cx.spawn_in(w, async move |this, cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let mut asks = Vec::new();
            while let Ok(f) = rx.try_recv() {
                asks.push(f);
            }
            if asks.is_empty() {
                continue;
            }
            let file = asks.into_iter().flatten().last();
            let opened = this.update_in(cx, |s, w, cx| {
                match file {
                    Some(_) => s.set_section(Section::Agents, w, cx),
                    None => {}
                }
                cx.activate(true);
                w.activate_window();
            });
            if opened.is_err() {
                break;
            }
        }
    })
    .detach();
}
