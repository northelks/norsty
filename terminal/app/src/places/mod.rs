//! The places of the window: the Lab and Agents sections fill the middle; the rest are the
//! desk's floating windows (company, position, order, the agents on a symbol, a program's
//! reader, watchlists, settings, help). This module maps a key to its view.

pub(crate) mod agents;
mod breadth;
mod company;
mod data;
pub(crate) mod detail;
mod diagnostics;
mod flame;
pub(crate) mod help;
mod lab;
pub mod page;
pub mod pick;
mod program;
mod research;
mod scenarios;
mod search;
mod session;
mod settings;
mod shadow;
mod shapes;
mod sim;
mod time_machine;
mod trade;
mod windows;

use gpui::{AnyElement, AnyView, AppContext, Context, SharedString, Window, prelude::*};
use nt_kit::Icon;
use nt_kit::desk::Rect;

use crate::shell::Shell;

#[derive(Debug, Clone)]
pub enum Arg {
    /// A paper run by its id: against the backtest.
    /// A symbol (company, agents on it, a position) or an order's id.
    Symbol(String),
    /// The tab a window opens on (Settings → Data).
    Tab(usize),
    /// A tab and the view inside it (Agents → Programs → Ledger).
    View(usize, usize),
}

pub struct Place {
    pub title: SharedString,
    pub code: SharedString,
    pub icon: Icon,
    pub view: AnyView,
    pub rect: Option<Rect>,
}

/// key, title, glyph, default width and height, persists between launches.
const PLACES: &[(&str, &str, Icon, f32, f32, bool)] = &[
    ("company", "Company", Icon::Info, 1120.0, 800.0, false),
    ("agentsOn", "Agents on the symbol", Icon::Agent, 900.0, 660.0, false),
    ("position", "Position", Icon::Account, 900.0, 660.0, false),
    ("order", "Order", Icon::List, 900.0, 660.0, false),
    ("program", "Program", Icon::Code, 1040.0, 820.0, false),
    ("agent", "Agent", Icon::Agent, 900.0, 660.0, false),
    ("diagnostics", "Diagnostics", Icon::System, 860.0, 640.0, false),
    ("settings", "Settings", Icon::Gear, 980.0, 760.0, false),
    ("gallery", "Chart gallery", Icon::Grid, 1180.0, 800.0, false),
    ("kit", "Component gallery", Icon::Grid, 1180.0, 820.0, false),
    ("layouts", "Layouts: P&F ↔ candles", Icon::Layouts, 1180.0, 760.0, true),
    ("notices", "Notifications", Icon::Bell, 640.0, 680.0, false),
    ("session", "The market's day", Icon::Clock, 780.0, 600.0, false),
    ("about", "About", Icon::Info, 620.0, 520.0, false),
    ("whatsNew", "What's new", Icon::Star, 860.0, 760.0, false),
    ("manual", "Manual", Icon::Book, 820.0, 700.0, false),
    ("feedback", "Feedback", Icon::Flag, 560.0, 480.0, false),
    ("listsManager", "Watchlists", Icon::List, 820.0, 640.0, false),
    ("pnfGrid", "P&F grid", Icon::Grid, 1100.0, 760.0, false),
];

/// The chart and component galleries open only in a dev build (TT1).
fn dev_only(key: &str) -> bool {
    matches!(key, "gallery" | "kit") && !cfg!(debug_assertions)
}

pub fn known(key: &str) -> bool {
    !dev_only(key) && PLACES.iter().any(|p| p.0 == key)
}

pub fn persists(key: &str) -> bool {
    PLACES.iter().any(|p| p.0 == key && p.5)
}

pub fn window_key(key: &str, arg: Option<&Arg>) -> String {
    match arg {
        Some(Arg::Symbol(id)) => format!("{key}:{id}"),
        _ => key.to_string(),
    }
}

pub fn make(key: &str, arg: Option<Arg>, w: &mut Window, cx: &mut Context<Shell>) -> Option<Place> {
    if dev_only(key) {
        return None;
    }
    let &(k, title, icon, pw, ph, _) = PLACES.iter().find(|p| p.0 == key)?;
    let sym = crate::hub::hub(cx).read(cx).symbol.clone();
    let code: SharedString = match (&arg, k) {
        (Some(Arg::Symbol(s)), "order") => s.chars().take(8).collect::<String>().into(),
        (Some(Arg::Symbol(s)), _) => s.clone().into(),
        (_, "pnfGrid" | "layouts") => sym.into(),
        _ => "".into(),
    };
    let view: AnyView = cx.new(|cx| page::Page::new(k, arg, cx)).into();
    let area = w.viewport_size();
    let (aw, ah) = (f32::from(area.width), f32::from(area.height));
    let (rw, rh) = (pw.min(aw - 120.0), ph.min(ah - 140.0));
    Some(Place {
        title: title.into(),
        code,
        icon,
        view,
        rect: Some(Rect {
            x: ((aw - 40.0 - rw) / 2.0).max(0.0),
            y: ((ah - 80.0 - rh) / 2.5).max(0.0),
            w: rw,
            h: rh,
        }),
    })
}

/// Draw a page by its key.
pub fn render(p: &mut page::Page, w: &mut Window, cx: &mut Context<page::Page>) -> AnyElement {
    match p.key {
        "data" => data::data(p, w, cx),
        "agents" | "lab" => agents::section(p, w, cx),
        "program" => program::program(p, w, cx),
        "company" => company::company(p, w, cx),
        "agentsOn" => detail::agents_on(p, w, cx),
        "position" => detail::position(p, w, cx),
        "order" => detail::order(p, w, cx),
        "notices" => windows::notices(p, w, cx),
        "session" => session::session(p, w, cx),
        "listsManager" => trade::lists_manager(p, w, cx),
        "agent" => agents::agent_window(p, w, cx),
        "diagnostics" => diagnostics::diagnostics(p, w, cx),
        "settings" => settings::settings(p, w, cx),
        "layouts" => lab::layouts(p, w, cx),
        "pnfGrid" => lab::pnf_grid(p, w, cx),
        "gallery" => lab::gallery(p, w, cx),
        "kit" => lab::kit(p, w, cx),
        "about" => help::about(p, w, cx),
        "whatsNew" => help::whats_new(p, w, cx),
        "manual" => help::manual(p, w, cx),
        "feedback" => help::feedback(p, w, cx),
        k => nt_kit::empty(k.to_string(), "not drawn yet").into_any_element(),
    }
}
