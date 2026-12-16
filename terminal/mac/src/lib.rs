//! macOS bits GPUI lacks (plan 2, `nt_mac`): window shots, system sounds and user
//! notifications, through the system's own tools so this crate stays free of unsafe code
//! until the menu-bar item needs AppKit (R7).

// The workspace denies unsafe code; AppKit and CoreGraphics are reached only through it.
#![expect(
    unsafe_code,
    reason = "the menu-bar item and the input taps call AppKit and CoreGraphics"
)]
// The root workspace's lints, relaxed where GPUI's own idioms trip them.
#![expect(
    missing_debug_implementations,
    reason = "GPUI views hold entities, tasks and closures that have no Debug"
)]

use std::process::Command;

/// Capture a screen rectangle (points, top-left origin) to a PNG. Needs the Screen
/// Recording permission for the app that runs us.
pub fn capture(r: (f32, f32, f32, f32), path: &str) -> bool {
    // The window itself when we can name it: other apps' windows over it do not get in.
    // A part of it is cut out of the window's picture afterwards.
    if let Some((n, (fx, fy, fw, fh), k)) = input::desk_window() {
        let ok = Command::new("/usr/sbin/screencapture")
            .args(["-x", "-o", "-l", &n.to_string(), path])
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            let (x, y, w, h) = (f64::from(r.0), f64::from(r.1), f64::from(r.2), f64::from(r.3));
            let whole = (x - fx).abs() < 2.0
                && (y - fy).abs() < 40.0
                && (w - fw).abs() < 2.0
                && (h - fh).abs() < 40.0;
            if whole {
                return true;
            }
            let (cx, cy) = (((x - fx) * k).round().max(0.0), ((y - fy) * k).round().max(0.0));
            let (cw, ch) = ((w * k).round(), (h * k).round());
            return Command::new("/usr/bin/sips")
                .args([
                    "-c",
                    &ch.to_string(),
                    &cw.to_string(),
                    "--cropOffset",
                    &cy.to_string(),
                    &cx.to_string(),
                    path,
                ])
                .stdout(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
        }
    }
    let (x, y, w, h) = r;
    Command::new("/usr/sbin/screencapture")
        .args([
            "-x",
            "-R",
            &format!("{},{},{},{}", x.round(), y.round(), w.round(), h.round()),
            path,
        ])
        .status()
        .is_ok_and(|s| s.success())
}

/// Play a system sound by name ("Tink", "Glass", "Basso") without blocking.
pub fn sound(name: &str) {
    let path = format!("/System/Library/Sounds/{name}.aiff");
    let _ = std::thread::Builder::new().name("nt-sound".into()).spawn(move || {
        let _ = Command::new("/usr/bin/afplay").arg(path).status();
    });
}

/// A user notification in the Notification Centre.
pub fn notify(title: &str, body: &str) {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!("display notification \"{}\" with title \"{}\"", esc(body), esc(title));
    let _ = std::thread::Builder::new().name("nt-notify".into()).spawn(move || {
        let _ = Command::new("/usr/bin/osascript").args(["-e", &script]).status();
    });
}

/// Open a path or URL with the default app.
pub fn open(target: &str) {
    let _ = Command::new("/usr/bin/open").arg(target).spawn();
}

/// Whether macOS asks for reduced motion.
pub fn reduce_motion() -> bool {
    Command::new("/usr/bin/defaults")
        .args(["read", "com.apple.universalaccess", "reduceMotion"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
}

pub mod input;
pub mod tray;
