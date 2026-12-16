//! Norsty Terminal in Rust on GPUI: the SDK's strategy lab over the user's Alpaca paper
//! account (market data and the local store through `norsty serve`).
//! The Terminal itself sends no order: orders come from strategies only.
//!
//! Flags: `--page <place>` opens a place at start, `--shot <file.png>` captures the window
//! after it settles and quits, `--gallery` opens the component gallery, `--no-splash` skips
//! the splash, `--control <port>` opens the control port for end-to-end checks
//! (`control.rs`), `--run <file>` opens the Lab on a strategy (`norsty view` starts the
//! Terminal so).

// The root workspace's lints, relaxed where GPUI's own idioms trip them.
#![expect(
    clippy::needless_pass_by_ref_mut,
    clippy::used_underscore_binding,
    clippy::unused_self,
    reason = "GPUI listeners and render helpers take `&mut Window` and `&mut Context` by convention; GPUI keeps a running task alive in a `_task` field that is only replaced or dropped; GPUI action handlers are methods with a fixed signature"
)]

mod cmds;
mod control;
mod feed;
mod hub;
mod market;
mod palette;
mod places;
mod prefs;
mod shell;
mod splash;

use std::borrow::Cow;

use gpui::{
    App, Bounds, Menu, MenuItem, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*,
    px, size,
};

use crate::cmds::Run;
use crate::shell::{Shell, StartOpts};

const FONTS: [&[u8]; 6] = [
    include_bytes!("../../assets/fonts/Rajdhani-Light.ttf"),
    include_bytes!("../../assets/fonts/Rajdhani-Regular.ttf"),
    include_bytes!("../../assets/fonts/Rajdhani-Medium.ttf"),
    include_bytes!("../../assets/fonts/Rajdhani-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/Rajdhani-Bold.ttf"),
    include_bytes!("../../assets/fonts/ShareTechMono-Regular.ttf"),
];

fn args() -> StartOpts {
    let mut o = StartOpts::default();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--page" => o.page = it.next(),
            "--shot" => o.shot = it.next(),
            "--gallery" => o.gallery = true,
            "--no-splash" => o.no_splash = true,
            "--run" => o.run = it.next().map(|f| (std::path::PathBuf::from(f), false)),
            "--ask" => o.ask = it.next(),
            "--control" => o.control = it.next().and_then(|p| p.parse().ok()),
            "--help" | "-h" => {
                println!(
                    "norsty-terminal [--page <place>] [--shot <file.png>] [--gallery] [--no-splash] [--control <port>] [--run <file>]"
                );
                std::process::exit(0);
            }
            _ => {}
        }
    }
    o
}

fn menus(cx: &mut App) {
    let item = |label: &str, id: &'static str| MenuItem::action(label.to_string(), Run(id));
    cx.set_menus(vec![
        Menu {
            name: "Norsty Terminal".into(),
            items: vec![
                item("About Norsty Terminal", "splash"),
                item("What's new", "whatsNew"),
                MenuItem::separator(),
                item("Settings…", "settings"),
                MenuItem::separator(),
                item("Quit Norsty Terminal", "quit"),
            ],
            disabled: false,
        },
        Menu {
            name: "View".into(),
            items: vec![
                item("Search", "everything"),
                item("Commands", "commands"),
                item("Command line", "commandLine"),
                MenuItem::separator(),
                item("Watchlist panel", "watchlist"),
                MenuItem::separator(),
                item("Full screen", "fullscreen"),
            ],
            disabled: false,
        },
        Menu {
            name: "Sections".into(),
            items: vec![
                item("Research", "research"),
                item("Agents", "agents"),
                item("Company of the symbol", "company"),
            ],
            disabled: false,
        },
        Menu {
            name: "Windows".into(),
            items: vec![
                item("Notifications", "notices"),
                MenuItem::separator(),
                item("Close window", "closeWindow"),
            ],
            disabled: false,
        },
        Menu {
            name: "Trading".into(), items: vec![item("Kill switch…", "kill")], disabled: false
        },
        Menu {
            name: "Help".into(),
            items: vec![
                item("Hotkeys", "hotkeys"),
                item("Manual", "manual"),
                item("Send feedback", "feedback"),
                MenuItem::separator(),
                item("Support Norsty…", "support"),
            ],
            disabled: false,
        },
    ]);
}

/// One instance (plan 11.16): a second start hands its file (or a request to show the
/// window) to the open one over `~/.norsty/app.sock` and quits. Shots and control-port runs
/// (the walk, the site shots) may run beside it.
fn hand_over(start: &StartOpts) -> bool {
    use std::io::Write as _;
    if start.shot.is_some() || start.control.is_some() {
        return false;
    }
    let path = crate::prefs::dir().join("app.sock");
    let Ok(mut s) = std::os::unix::net::UnixStream::connect(&path) else { return false };
    let msg = match &start.run {
        Some((file, _)) => serde_json::json!({"file": file}),
        None => serde_json::json!({"show": true}),
    };
    match writeln!(s, "{msg}") {
        Ok(()) => true,
        Err(e) => {
            eprintln!("norsty-terminal: the open instance did not take the hand-over: {e}");
            false
        }
    }
}

/// A panic goes to `~/.norsty/crash.log` too: started from Finder, the app has no stderr.
fn crash_log() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write as _;
        let path = prefs::dir().join("crash.log");
        let text = format!(
            "--- {} · {}\n{info}\n{}\n",
            nt_data::now(),
            env!("CARGO_PKG_VERSION"),
            std::backtrace::Backtrace::force_capture()
        );
        match std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(text.as_bytes()) {
                    eprintln!("crash log: {e}");
                }
            }
            Err(e) => eprintln!("crash log {}: {e}", path.display()),
        }
        default(info);
    }));
}

fn main() {
    crash_log();
    let start = args();
    if hand_over(&start) {
        println!("norsty-terminal: handed to the open window");
        return;
    }
    gpui_platform::application().run(move |cx: &mut App| {
        let _ = cx.text_system().add_fonts(FONTS.iter().map(|f| Cow::Borrowed(*f)).collect());
        let mut prefs = prefs::Prefs::load();
        if nt_mac::reduce_motion() && prefs.motion == "full" {
            prefs.motion = "calm".into();
        }
        nt_kit::bind(cx);
        cmds::bind(cx, &prefs.hotkeys);
        menus(cx);
        // The demo store first: the feed starts on it (stage D).
        if !prefs.own_alpaca {
            hub::ensure_demo();
        }
        hub::init(cx, prefs);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        // The splash is its own small window in the middle of the screen (as the Flutter
        // app's), never full screen; the main window opens when it is done.
        if !start.no_splash && start.shot.is_none() {
            splash_window(cx, false, Some(start));
        } else {
            open_main(start, cx);
        }
        cx.activate(true);
    });
}

/// The splash in its own small window in the middle of the screen (never full screen): at
/// start, then the main window opens; `quiet` (About, the icon in the status line) waits
/// for a click and only closes.
pub fn splash_window(cx: &mut App, quiet: bool, then: Option<StartOpts>) {
    let b = Bounds::centered(None, size(px(760.), px(460.)), cx);
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(b)),
            titlebar: Some(TitlebarOptions {
                title: None,
                appears_transparent: true,
                traffic_light_position: Some(point(px(-100.), px(-100.))),
            }),
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        },
        move |_, cx| {
            cx.new(|cx| if quiet { splash::Splash::quiet(cx) } else { splash::Splash::new(cx) })
        },
    );
    let splash = match opened {
        Ok(s) => s,
        Err(e) => {
            eprintln!("splash: {e}");
            if let Some(st) = then {
                open_main(st, cx);
            }
            return;
        }
    };
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
            if splash.read_with(cx, |s, _| s.done()).unwrap_or(true) {
                break;
            }
        }
        cx.update(|cx| {
            if let Some(st) = then {
                open_main(st, cx);
            }
            if splash.update(cx, |_, w, _| w.remove_window()).is_err() {
                eprintln!("splash: already closed");
            }
        });
    })
    .detach();
}

/// The main window, with the shell (the splash, if any, has its own window).
fn open_main(start: StartOpts, cx: &mut App) {
    let mut start = start;
    start.no_splash = true;
    let bounds = Bounds::centered(None, size(px(1840.), px(1100.)), cx);
    let start2 = start.clone();
    cx.open_window(
        WindowOptions {
            window_bounds: Some(if start.shot.is_some() {
                WindowBounds::Windowed(bounds)
            } else {
                WindowBounds::Maximized(bounds)
            }),
            titlebar: Some(TitlebarOptions {
                title: Some("Norsty".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.), px(18.))),
            }),
            window_min_size: Some(size(px(1280.), px(760.))),
            ..Default::default()
        },
        move |w, cx| cx.new(|cx| Shell::new(start2, w, cx)),
    )
    .expect("open the window");
    cx.activate(true);
}
