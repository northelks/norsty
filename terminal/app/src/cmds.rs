//! The one table of commands (a port of `models/commands.dart`, widened per plan 3.3):
//! id, palette text, command-line name, glyph, default key and the key context. The keymap,
//! the Cmd-K palette, the `:` line, the transcript, the app menu, the hotkeys overlay and
//! Settings → Hotkeys all read it. What a command does lives in the shell, keyed by id.

use std::collections::HashMap;

use gpui::{Action, App, KeyBinding};
use nt_kit::Icon;

/// Run a command by id. One action for all: the keymap binds keys to `Run(id)`.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = nt, no_json)]
pub struct Run(pub &'static str);

#[derive(Debug, Clone, Copy)]
pub struct Cmd {
    pub id: &'static str,
    pub label: &'static str,
    pub cli: &'static str,
    pub icon: Icon,
    /// GPUI keystrokes ("cmd-k", "g g"), or "".
    pub key: &'static str,
    /// Key context: None = everywhere, "Chart", "Desk", "Console".
    pub ctx: Option<&'static str>,
    pub palette: bool,
    pub group: &'static str,
}

const fn c(
    id: &'static str,
    label: &'static str,
    cli: &'static str,
    icon: Icon,
    key: &'static str,
    group: &'static str,
) -> Cmd {
    Cmd { id, label, cli, icon, key, ctx: None, palette: true, group }
}
const fn k(
    id: &'static str,
    label: &'static str,
    cli: &'static str,
    icon: Icon,
    key: &'static str,
    ctx: &'static str,
    group: &'static str,
) -> Cmd {
    Cmd { id, label, cli, icon, key, ctx: Some(ctx), palette: true, group }
}

pub const CMDS: &[Cmd] = &[
    // Search and palettes.
    Cmd {
        palette: false,
        ..c(
            "everything",
            "Search everything: tickers, places, commands",
            "search",
            Icon::Search,
            "cmd-k",
            "Search",
        )
    },
    Cmd {
        palette: false,
        ..c("tickers", "Search tickers", "tickers", Icon::Search, "cmd-p", "Search")
    },
    Cmd {
        palette: false,
        ..c("commands", "Commands", "commands", Icon::Terminal, "cmd-shift-p", "Search")
    },
    c("commandLine", "Command line (:)", "command-line", Icon::Terminal, "cmd-;", "Search"),
    // Places.
    c(
        "research",
        "Research: the market through the agents, paper positions and orders",
        "research",
        Icon::Candles,
        "cmd-1",
        "Places",
    ),
    c(
        "agents",
        "Agents: overview, programs and gates, processes, log, theses, research tools",
        "agents",
        Icon::Agent,
        "cmd-2",
        "Places",
    ),
    c("company", "Company of the symbol (a window)", "company", Icon::Info, "cmd-4", "Places"),
    c("splash", "The Norsty Terminal splash", "splash", Icon::Info, "", "Help"),
    c(
        "diagnostics",
        "Diagnostics: frames and views",
        "diagnostics",
        Icon::System,
        "cmd-alt-d",
        "Places",
    ),
    c("settings", "Settings", "settings", Icon::Gear, "cmd-,", "Places"),
    c("gallery", "Chart gallery", "gallery", Icon::Grid, "cmd-g", "Places"),
    c("layouts", "Layouts: P&F and candles in sync", "layouts", Icon::Layouts, "", "Places"),
    // Windows.
    c("notices", "Notifications", "notifications", Icon::Bell, "cmd-shift-n", "Windows"),
    c(
        "session",
        "The market's day: sessions and the time to the open",
        "session",
        Icon::Clock,
        "",
        "Windows",
    ),
    c("about", "About Norsty Terminal", "about", Icon::Info, "", "Help"),
    c("whatsNew", "What's new", "whats-new", Icon::Star, "", "Help"),
    c("mvp", "The MVP: what is real and what is not", "mvp", Icon::Info, "", "Help"),
    c("hotkeys", "Hotkeys of this place", "hotkeys", Icon::Keyboard, "cmd-/", "Help"),
    c("manual", "Manual: the site and the source", "manual", Icon::Book, "", "Help"),
    c("feedback", "Send feedback", "feedback", Icon::Flag, "", "Help"),
    c("support", "Support Norsty (donations)", "support", Icon::Star, "", "Help"),
    // Panels of the desk.
    c("watchlist", "Watchlist panel", "watchlist-panel", Icon::List, "cmd-l", "Panels"),
    c("agentsPanel", "Agents panel in Research", "agents-panel", Icon::Agent, "cmd-j", "Panels"),
    // Windows management.
    c("closeWindow", "Close the top window", "close-window", Icon::Close, "cmd-w", "Window"),
    c("nextWindow", "Next window", "next-window", Icon::Layouts, "cmd-`", "Window"),
    c("snapLeft", "Window: left half", "snap-left", Icon::ChevronLeft, "cmd-shift-left", "Window"),
    c(
        "snapRight",
        "Window: right half",
        "snap-right",
        Icon::ChevronRight,
        "cmd-shift-right",
        "Window",
    ),
    c("snapUp", "Window: top half", "snap-up", Icon::ChevronUp, "cmd-shift-up", "Window"),
    c(
        "snapDown",
        "Window: bottom half",
        "snap-down",
        Icon::ChevronDown,
        "cmd-shift-down",
        "Window",
    ),
    c(
        "regionNext",
        "Next focus region",
        "region-next",
        Icon::ChevronRight,
        "cmd-alt-right",
        "Window",
    ),
    c(
        "regionPrev",
        "Previous focus region",
        "region-prev",
        Icon::ChevronLeft,
        "cmd-alt-left",
        "Window",
    ),
    c(
        "hints",
        "Hint mode: letters over everything clickable",
        "hints",
        Icon::Keyboard,
        "",
        "Window",
    ),
    c("fullscreen", "Full screen", "fullscreen", Icon::Max, "ctrl-cmd-f", "Window"),
    // The chart (keys only while the chart has focus).
    k("chartCandles", "Chart: candles", "chart-candles", Icon::Candles, "[", "Chart", "Chart"),
    c(
        "chartGrid",
        "Research: candle grid 1×1, 2×2, 3×2",
        "chart-grid",
        Icon::Grid,
        "cmd-shift-g",
        "Chart",
    ),
    k("chartPnf", "Chart: P&F", "chart-pnf", Icon::Pnf, "]", "Chart", "Chart"),
    k("chartBoth", "Chart: P&F and candles", "chart-both", Icon::Layouts, "\\", "Chart", "Chart"),
    k("chartTokens", "Chart: the P&F as tokens", "chart-tokens", Icon::Grid, "", "Chart", "Chart"),
    k("tfDown", "Chart: shorter timeframe", "timeframe-down", Icon::Clock, ",", "Chart", "Chart"),
    k("tfUp", "Chart: longer timeframe", "timeframe-up", Icon::Clock, ".", "Chart", "Chart"),
    k("zoomIn", "Chart: zoom in", "zoom-in", Icon::Plus, "=", "Chart", "Chart"),
    k("zoomOut", "Chart: zoom out", "zoom-out", Icon::Minus, "-", "Chart", "Chart"),
    k("panLeft", "Chart: back in time", "pan-left", Icon::ChevronLeft, "left", "Chart", "Chart"),
    k(
        "panRight",
        "Chart: forward in time",
        "pan-right",
        Icon::ChevronRight,
        "right",
        "Chart",
        "Chart",
    ),
    k("resetView", "Chart: reset the view", "reset-view", Icon::Restore, "0", "Chart", "Chart"),
    k(
        "selectMode",
        "Chart: select a range (arrows stretch it)",
        "select",
        Icon::Scanner,
        "v",
        "Chart",
        "Chart",
    ),
    k(
        "columnView",
        "Chart: the P&F column under the cursor",
        "column-view",
        Icon::Pnf,
        "c",
        "Chart",
        "Chart",
    ),
    k("symbolMenu", "Chart: the symbol menu", "symbol-menu", Icon::List, "m", "Chart", "Chart"),
    k(
        "watchToggle",
        "Add or remove {symbol} in the watchlist",
        "watch",
        Icon::Star,
        "shift-w",
        "Chart",
        "Chart",
    ),
    c("extHours", "Chart: extended hours on / off", "ext-hours", Icon::Clock, "", "Chart"),
    c("pnfAutoBox", "P&F: box from ATR on / off", "pnf-auto-box", Icon::Pnf, "", "Chart"),
    c("pnfGrid", "P&F: box and reversal grid", "pnf-grid", Icon::Grid, "", "Chart"),
    c(
        "selectionToShell",
        "Copy the selection as shell options",
        "selection-to-shell",
        Icon::Copy,
        "",
        "Chart",
    ),
    // Symbols and lists.
    c(
        "symbolPrev",
        "Previous ticker in the watchlist",
        "symbol-prev",
        Icon::ChevronUp,
        "alt-up",
        "Lists",
    ),
    c(
        "symbolNext",
        "Next ticker in the watchlist",
        "symbol-next",
        Icon::ChevronDown,
        "alt-down",
        "Lists",
    ),
    c("listNext", "Next watchlist", "list-next", Icon::List, "alt-]", "Lists"),
    c("listPrev", "Previous watchlist", "list-prev", Icon::List, "alt-[", "Lists"),
    c("listsManager", "Manage watchlists", "lists", Icon::List, "", "Lists"),
    // Strategies.
    // Trading.
    c(
        "kill",
        "Kill switch: halt the paper account's orders",
        "kill",
        Icon::Kill,
        "cmd-shift-escape",
        "Trading",
    ),
    // Files.
    c("export", "Export the chart as PNG", "export-chart", Icon::Export, "cmd-shift-s", "Files"),
    c("snapshot", "Snapshot of the window", "snapshot", Icon::Copy, "cmd-s", "Files"),
    c(
        "exportWatchCsv",
        "Export the watchlist: CSV",
        "export-watchlist-csv",
        Icon::Export,
        "",
        "Files",
    ),
    // Views and tools.
    c("frameTimes", "Frame times: on / off", "frame-times", Icon::Chart, "", "Views"),
    c("quit", "Quit or hide in the menu bar", "quit", Icon::Close, "", "App"),
];

pub fn by_id(id: &str) -> Option<&'static Cmd> {
    CMDS.iter().find(|c| c.id == id)
}

pub fn by_name(name: &str) -> Option<&'static Cmd> {
    CMDS.iter().find(|c| c.cli == name || c.id == name)
}

/// `⇧⌘K` from `cmd-shift-k`.
pub fn key_label(k: &str) -> String {
    k.split(' ')
        .map(|stroke| {
            let parts: Vec<&str> = stroke.split('-').collect();
            let (mods, key) = if stroke.ends_with("--") {
                (&parts[..parts.len() - 2], "-")
            } else {
                (&parts[..parts.len() - 1], *parts.last().unwrap_or(&""))
            };
            let mut s = String::new();
            for m in ["ctrl", "alt", "shift", "cmd"] {
                if mods.contains(&m) {
                    s.push_str(match m {
                        "ctrl" => "⌃",
                        "alt" => "⌥",
                        "shift" => "⇧",
                        _ => "⌘",
                    });
                }
            }
            s.push_str(&match key {
                "left" => "←".into(),
                "right" => "→".into(),
                "up" => "↑".into(),
                "down" => "↓".into(),
                "escape" => "Esc".into(),
                "enter" => "↩".into(),
                "space" => "Space".into(),
                "backspace" => "⌫".into(),
                k => k.to_uppercase(),
            });
            s
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Bind every command's key, with the user's overrides from the settings.
pub fn bind(cx: &mut App, overrides: &HashMap<String, String>) {
    let mut v = Vec::new();
    for c in CMDS {
        let key = overrides.get(c.id).map(String::as_str).unwrap_or(c.key);
        if key.is_empty() {
            continue;
        }
        v.push(KeyBinding::new(nt_kit::intern(key), Run(c.id), c.ctx));
    }
    // Neovim-style region moves and Esc as extra keys.
    v.push(KeyBinding::new("ctrl-w l", Run("regionNext"), None));
    v.push(KeyBinding::new("ctrl-w h", Run("regionPrev"), None));
    v.push(KeyBinding::new("escape", Run("escape"), Some("Desk")));
    v.push(KeyBinding::new("f", Run("hints"), Some("Desk")));
    v.push(KeyBinding::new("shift-f", Run("hintsAll"), Some("Desk")));
    v.push(KeyBinding::new(":", Run("commandLine"), Some("Desk")));
    v.push(KeyBinding::new("cmd-q", Run("quit"), None));
    cx.bind_keys(v);
}

/// Conflicts: two commands on one key in overlapping contexts.
pub fn conflicts(overrides: &HashMap<String, String>) -> Vec<(&'static str, &'static str, String)> {
    let mut seen: HashMap<(String, Option<&str>), &'static str> = HashMap::new();
    let mut out = Vec::new();
    for c in CMDS {
        let key = overrides.get(c.id).cloned().unwrap_or_else(|| c.key.to_string());
        if key.is_empty() {
            continue;
        }
        if let Some(prev) = seen.insert((key.clone(), c.ctx), c.id) {
            out.push((prev, c.id, key));
        }
    }
    out
}
