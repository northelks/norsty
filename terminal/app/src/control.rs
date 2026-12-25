//! The control port (`control_service.dart`): a small HTTP server on 127.0.0.1 that drives
//! the window for end-to-end checks. It is off unless `--control <port>` (or
//! `NT_CONTROL=<port>`) is given, listens on the loopback only, and can do nothing a
//! person at the keyboard could not: synthetic mouse and keys, commands from the palette,
//! the state of the desk, a screenshot. It never places an order on its own; a command
//! that would is the same one a click would run, under the same approvals.
//!
//! Requests (GET, answers are JSON):
//! - `/ping`
//! - `/state` — symbol, venue, list, mode, timeframe, chart views and rectangles, the levels
//!   on the chart with their tag boxes, open windows, console and popovers
//! - `/command?do=run&id=<command>` — any palette command (`company`, `book`, `balance`…)
//! - `/command?do=symbol&s=NVDA`
//! - `/command?do=tap&x=..&y=..[&button=right][&count=2][&shift=1]`
//! - `/command?do=hover&x=..&y=..`
//! - `/command?do=drag&x0=..&y0=..&x1=..&y1=..[&steps=12][&shift=1]`
//! - `/command?do=scroll&x=..&y=..&dy=..[&dx=..]`
//! - `/command?do=key&k=cmd-k`
//! - `/screenshot?path=/tmp/x.png[&x=..&y=..&w=..&h=..]`

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use gpui::{AsyncWindowContext, Context, Keystroke, WeakEntity, Window};
use nt_mac::input::{Mouse, mouse, scroll};
use serde_json::{Value, json};

use crate::shell::Shell;

pub struct Req {
    pub path: String,
    pub q: HashMap<String, String>,
}

impl Req {
    fn f(&self, k: &str) -> f32 {
        self.q.get(k).and_then(|v| v.parse().ok()).unwrap_or(0.0)
    }
    fn s(&self, k: &str) -> String {
        self.q.get(k).cloned().unwrap_or_default()
    }
    fn on(&self, k: &str) -> bool {
        self.q.get(k).is_some_and(|v| v == "1" || v == "true")
    }
}

type Msg = (Req, Sender<String>);

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    out.push(v);
                    i += 2;
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// The port from `--control` or `NT_CONTROL`, if any.
pub fn port(flag: Option<u16>) -> Option<u16> {
    flag.or_else(|| std::env::var("NT_CONTROL").ok().and_then(|v| v.parse().ok()))
}

/// Listen on 127.0.0.1:<port> on a thread; requests reach the window through a channel the
/// UI drains every few milliseconds.
pub fn start(port: u16, w: &mut Window, cx: &mut Context<Shell>) {
    let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
    std::thread::spawn(move || {
        let Ok(l) = TcpListener::bind(("127.0.0.1", port)) else {
            eprintln!("control: port {port} is busy");
            return;
        };
        eprintln!("control: listening on 127.0.0.1:{port}");
        for stream in l.incoming().flatten() {
            let mut r = BufReader::new(match stream.try_clone() {
                Ok(s) => s,
                Err(_) => continue,
            });
            let mut line = String::new();
            if r.read_line(&mut line).is_err() {
                continue;
            }
            // Drain the headers.
            let mut h = String::new();
            while r.read_line(&mut h).is_ok_and(|n| n > 2) {
                h.clear();
            }
            let target = line.split_whitespace().nth(1).unwrap_or("/").to_string();
            let (path, query) = target.split_once('?').unwrap_or((&target, ""));
            let q = query
                .split('&')
                .filter(|p| !p.is_empty())
                .map(|p| {
                    p.split_once('=')
                        .map_or((decode(p), String::new()), |(k, v)| (decode(k), decode(v)))
                })
                .collect();
            let (rtx, rrx) = channel();
            let body = if tx.send((Req { path: path.to_string(), q }, rtx)).is_ok() {
                rrx.recv_timeout(Duration::from_secs(15))
                    .unwrap_or_else(|_| r#"{"error":"timeout"}"#.into())
            } else {
                r#"{"error":"window gone"}"#.into()
            };
            let mut s = stream;
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
        }
    });
    cx.spawn_in(w, async move |this, cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(8)).await;
            while let Ok((req, reply)) = rx.try_recv() {
                let out = handle(&this, req, cx).await;
                let _ = reply.send(out.to_string());
            }
        }
    })
    .detach();
}

async fn frame(cx: &mut AsyncWindowContext) {
    let _ = cx.update(|w, _| w.refresh());
    cx.background_executor().timer(Duration::from_millis(34)).await;
}

async fn handle(this: &WeakEntity<Shell>, req: Req, cx: &mut AsyncWindowContext) -> Value {
    match req.path.as_str() {
        "/ping" => json!({"ok": true}),
        "/state" => this
            .update_in(cx, |s, w, cx| s.control_state(w, cx))
            .unwrap_or(json!({"error": "no shell"})),
        "/screenshot" => {
            frame(cx).await;
            let path = req.q.get("path").cloned().unwrap_or_else(|| {
                crate::prefs::dir()
                    .join("shots")
                    .join(format!("control-{}.png", crate::data::now()))
                    .to_string_lossy()
                    .to_string()
            });
            let r = cx.update(|w, _| {
                let b = w.bounds();
                let (bx, by) = (f32::from(b.origin.x), f32::from(b.origin.y));
                if req.q.contains_key("w") {
                    (bx + req.f("x"), by + req.f("y"), req.f("w"), req.f("h"))
                } else {
                    (bx, by, f32::from(b.size.width), f32::from(b.size.height))
                }
            });
            let ok = r.is_ok_and(|r| nt_mac::capture(r, &path));
            json!({"ok": ok, "path": path})
        }
        "/command" => {
            let what = req.s("do");
            // Window points: the events go to the window itself.
            let (ox, oy) = (0.0, 0.0);
            let (x, y) = (ox + f64::from(req.f("x")), oy + f64::from(req.f("y")));
            let (shift, cmd) = (req.on("shift"), req.on("cmd"));
            match what.as_str() {
                "run" => {
                    let id = req.s("id");
                    let ok = this.update_in(cx, |s, w, cx| s.run_dyn(&id, w, cx)).unwrap_or(false);
                    frame(cx).await;
                    json!({"ok": ok, "run": id})
                }
                "symbol" => {
                    let sym = req.s("s").to_uppercase();
                    let _ = this.update_in(cx, |s, _, cx| s.set_symbol(&sym, cx));
                    frame(cx).await;
                    json!({"ok": true, "symbol": sym})
                }
                "hover" => {
                    let ok = mouse(Mouse::Move, x, y, false, 0, shift, cmd);
                    frame(cx).await;
                    json!({"ok": ok})
                }
                "tap" => {
                    let right = req.s("button") == "right";
                    let count = req.q.get("count").and_then(|v| v.parse().ok()).unwrap_or(1i64);
                    mouse(Mouse::Move, x, y, false, 0, shift, cmd);
                    frame(cx).await;
                    let mut ok = true;
                    for c in 1..=count {
                        ok &= mouse(Mouse::Down, x, y, right, c, shift, cmd);
                        cx.background_executor().timer(Duration::from_millis(16)).await;
                        ok &= mouse(Mouse::Up, x, y, right, c, shift, cmd);
                        cx.background_executor().timer(Duration::from_millis(16)).await;
                    }
                    frame(cx).await;
                    json!({"ok": ok})
                }
                "drag" => {
                    let (x0, y0) = (ox + f64::from(req.f("x0")), oy + f64::from(req.f("y0")));
                    let (x1, y1) = (ox + f64::from(req.f("x1")), oy + f64::from(req.f("y1")));
                    let steps =
                        req.q.get("steps").and_then(|v| v.parse().ok()).unwrap_or(12usize).max(1);
                    mouse(Mouse::Move, x0, y0, false, 0, shift, cmd);
                    frame(cx).await;
                    let mut ok = mouse(Mouse::Down, x0, y0, false, 1, shift, cmd);
                    for k in 1..=steps {
                        let f = k as f64 / steps as f64;
                        ok &= mouse(
                            Mouse::Drag,
                            x0 + (x1 - x0) * f,
                            y0 + (y1 - y0) * f,
                            false,
                            0,
                            shift,
                            cmd,
                        );
                        cx.background_executor().timer(Duration::from_millis(14)).await;
                    }
                    ok &= mouse(Mouse::Up, x1, y1, false, 1, shift, cmd);
                    frame(cx).await;
                    json!({"ok": ok})
                }
                "scroll" => {
                    mouse(Mouse::Move, x, y, false, 0, shift, cmd);
                    let ok = scroll(x, y, f64::from(req.f("dx")), f64::from(req.f("dy")), shift);
                    frame(cx).await;
                    json!({"ok": ok})
                }
                "key" => {
                    let k = req.s("k");
                    let ok = match Keystroke::parse(norsty_ui::intern(&k)) {
                        Ok(ks) => cx.update(|w, cx| w.dispatch_keystroke(ks, cx)).unwrap_or(false),
                        Err(_) => false,
                    };
                    frame(cx).await;
                    json!({"ok": ok, "key": k})
                }
                _ => json!({"error": format!("unknown do={what}")}),
            }
        }
        p => json!({"error": format!("unknown path {p}")}),
    }
}
