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
    pub start_place: String,
    pub clock_24h: bool,
    pub thin_space: bool,
    /// What Cmd-Q does: "ask", "hide", "quit".
    pub on_quit: String,
    pub hotkeys: HashMap<String, String>,
    pub console_height: u8,
    pub console_open: bool,
    pub console_context: bool,
    pub watch_panel: bool,
    /// Research shows the agents on the right.
    pub agents_panel: bool,
    pub symbol: String,
    pub list: usize,
    pub chart_mode: String,
    pub tf: String,
    pub ext: bool,
    pub pnf_box: f64,
    pub pnf_auto: bool,
    pub pnf_reversal: i64,
    pub pnf_method: String,
    pub pnf_points: bool,
    pub windows: Vec<WinRect>,
    pub open_windows: Vec<String>,
    pub crash_reports: bool,
    pub telemetry: bool,
    pub sounds: bool,
    pub os_notifications: bool,
    pub frame_times: bool,
    /// The user connected their own Alpaca paper (stage D): the market is theirs, not the
    /// demo's.
    pub own_alpaca: bool,
    pub seen_version: String,
    /// What Edit opens: `nvim-kitty`, `nvim-ghostty` or `vscode` (`nt_kit::editor`).
    pub editor: String,
    /// The user's watchlists (2026-11-30): each with its realtime top.
    pub watchlists: Vec<nt_data::WatchList>,
    /// The section in front: "research" or "agents" (older "market" and "lab" still read).
    pub section: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            font_scale: "Normal".into(),
            colorblind: false,
            dense: false,
            motion: "full".into(),
            start_place: "research".into(),
            clock_24h: true,
            thin_space: true,
            on_quit: "ask".into(),
            hotkeys: HashMap::new(),
            console_height: 1,
            console_open: false,
            console_context: true,
            watch_panel: true,
            agents_panel: true,
            symbol: "NVDA".into(),
            list: 0,
            chart_mode: "both".into(),
            tf: "1D".into(),
            ext: false,
            pnf_box: 1.0,
            pnf_auto: false,
            pnf_reversal: 3,
            pnf_method: "hl".into(),
            pnf_points: false,
            windows: Vec::new(),
            open_windows: Vec::new(),
            crash_reports: false,
            telemetry: false,
            sounds: true,
            os_notifications: true,
            frame_times: false,
            own_alpaca: false,
            seen_version: String::new(),
            editor: "nvim-kitty".into(),
            watchlists: Vec::new(),
            section: "agents".into(),
        }
    }
}

pub fn dir() -> PathBuf {
    nt_data::paths::home()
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
