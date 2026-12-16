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
    /// The Agents tab to open first (`--page agents:runtime`).
    agents_tab: Option<(usize, usize)>,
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

mod bar;
mod commands;
mod inspect;
mod overlays;
mod windows;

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
                        nt_data::Change::OrderNew(_) | nt_data::Change::OrderCancelled(_) => None,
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
            agents_tab: None,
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
            } else if let Some(tab) = p.strip_prefix("agents:") {
                s.agents_tab = places::agents::tab_of(tab);
                s.set_section(Section::Agents, w, cx);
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
        inspect::lab_socket(w, cx);
        if s.start.gallery {
            s.open_place("kit", w, cx);
        }
        let sec = s.section;
        s.set_section(sec, w, cx);
        s
    }
}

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
                        let tab = self.agents_tab.map(|(tab, sub)| places::Arg::View(tab, sub));
                        let v: AnyView =
                            cx.new(|cx| places::page::Page::new("agents", tab, cx)).into();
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
