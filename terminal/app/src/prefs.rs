//! Settings between launches (a port of `settings_service.dart`): a JSON file beside the
//! first desk's settings, `~/.norsty/terminal-rs.json` (the name kept from the rewrite). Missing fields take their
//! defaults, so old files keep working.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WinRect {
    pub key: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for WinRect {
    fn default() -> Self {
        Self { key: String::new(), x: 80.0, y: 60.0, w: 760.0, h: 520.0 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub font_scale: String,
    pub colorblind: bool,
    /// Rows a quarter lower.
    pub dense: bool,
    pub motion: String,
    /// What Cmd-Q does: "ask", "hide", "quit".
    pub on_quit: String,
    pub hotkeys: HashMap<String, String>,
    pub watch_panel: bool,
    /// The Market shows its side panel on the right.
    pub strategy_panel: bool,
    pub symbol: String,
    pub list: usize,
    pub ext: bool,
    pub windows: Vec<WinRect>,
    pub open_windows: Vec<String>,
    pub sounds: bool,
    pub os_notifications: bool,
    pub frame_times: bool,
    /// The user connected their own Alpaca paper (stage D): the market is theirs, not the
    /// demo's.
    pub own_alpaca: bool,
    /// The user's watchlists (2026-11-30): each with its realtime top.
    pub watchlists: Vec<crate::data::WatchList>,
    /// The section in front: "market", "strategies" or "agents".
    pub section: String,
    /// Captions and fields among a strategy's code; without them the file as it is.
    pub code_notes: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            font_scale: "Normal".into(),
            colorblind: false,
            dense: false,
            motion: "full".into(),
            on_quit: "ask".into(),
            hotkeys: HashMap::new(),
            watch_panel: true,
            strategy_panel: true,
            symbol: "NVDA".into(),
            list: 0,
            ext: false,
            windows: Vec::new(),
            open_windows: Vec::new(),
            sounds: true,
            os_notifications: true,
            frame_times: false,
            own_alpaca: false,
            watchlists: Vec::new(),
            section: "market".into(),
            code_notes: true,
        }
    }
}

pub fn dir() -> PathBuf {
    crate::data::paths::home()
}

fn path() -> PathBuf {
    dir().join("terminal-rs.json")
}

impl Prefs {
    pub fn load() -> Self {
        std::fs::read_to_string(path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        let tmp = path().with_extension("json.tmp");
        let saved = std::fs::create_dir_all(dir())
            .and_then(|()| std::fs::write(&tmp, serde_json::to_vec_pretty(self)?))
            .and_then(|()| std::fs::rename(&tmp, path()));
        if let Err(e) = saved {
            eprintln!("norsty terminal: the preferences were not saved: {e}");
        }
    }
    pub fn rect(&self, key: &str) -> Option<&WinRect> {
        self.windows.iter().find(|w| w.key == key)
    }
}
