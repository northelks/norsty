//! Drives the running Terminal through its control port (`norsty-terminal --no-splash
//! --control 8766`): `cargo xtask walk` checks the chart gestures and every window and keeps
//! a screenshot per step, `cargo xtask shots` takes the site's screenshots
//! (`../norsty-site/org/media/shots/*.jpg`). Made-up data only; neither approves nor places an order.

use anyhow::{Context, bail};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The control port of a running Terminal.
struct Desk {
    port: u16,
}

impl Desk {
    fn connect(port: u16) -> anyhow::Result<Self> {
        let d = Self { port };
        d.get("/ping").with_context(|| format!("no control port on {port}"))?;
        Ok(d)
    }

    /// One GET on the loopback port; the body is JSON.
    fn get(&self, path: &str) -> anyhow::Result<Value> {
        let mut s = TcpStream::connect(("127.0.0.1", self.port))?;
        s.set_read_timeout(Some(Duration::from_secs(30)))?;
        write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")?;
        let mut raw = Vec::new();
        s.read_to_end(&mut raw)?;
        let text = String::from_utf8_lossy(&raw);
        let (head, body) = text.split_once("\r\n\r\n").context("no HTTP body")?;
        if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
            bail!("{path}: {}", head.lines().next().unwrap_or(""));
        }
        let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
            unchunk(body)
        } else {
            body.to_string()
        };
        Ok(serde_json::from_str(&body)?)
    }

    /// A control command (`do=...`), then a pause for the app to settle.
    fn cmd(&self, q: &str, pause: f64) -> anyhow::Result<Value> {
        let r = self.get(&format!("/command?{q}"))?;
        std::thread::sleep(Duration::from_secs_f64(pause));
        Ok(r)
    }

    fn run(&self, id: &str, pause: f64) -> anyhow::Result<bool> {
        Ok(self.cmd(&format!("do=run&id={id}"), pause)?["ok"].as_bool().unwrap_or(false))
    }

    fn state(&self) -> anyhow::Result<Value> {
        self.get("/state")
    }

    fn shot(&self, path: &Path, rect: Option<(f64, f64, f64, f64)>) -> anyhow::Result<()> {
        let mut q = format!("/screenshot?path={}", path.display());
        if let Some((x, y, w, h)) = rect {
            q += &format!("&x={x}&y={y}&w={w}&h={h}");
        }
        self.get(&q).map(|_| ())
    }
}

/// The body of a chunked response.
fn unchunk(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some((size, tail)) = rest.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if n == 0 || tail.len() < n {
            break;
        }
        out.push_str(&tail[..n]);
        rest = tail[n..].trim_start_matches("\r\n");
    }
    out
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// The walk's windows (each opened, shot and closed).
const WALK_WINDOWS: &[&str] = &[
    "company",
    "notices",
    "agentsOn",
    "settings",
    "diagnostics",
    "listsManager",
    "pnfGrid",
    "about",
    "manual",
];

struct Walk {
    desk: Desk,
    out: PathBuf,
    n: usize,
    fails: Vec<String>,
}

impl Walk {
    fn shot(&mut self, name: &str) -> anyhow::Result<()> {
        self.n += 1;
        let p = self.out.join(format!("{:02}-{name}.png", self.n));
        self.desk.shot(&p, None)
    }

    fn check(&mut self, what: &str, ok: bool) {
        println!("  {} {what}", if ok { "ok  " } else { "FAIL" });
        if !ok {
            self.fails.push(what.to_string());
        }
    }
}

/// `cargo xtask walk`: chart gestures (pan, wheel zoom, price-axis stretch, double-click
/// reset, shift-drag selection), level tags (hover detail, click opens the position), the
/// right-click menu, keys, then the panels and every window; the state is checked after each
/// gesture. Fails when a check fails.
pub fn walk(port: u16, out: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(out)?;
    let mut w = Walk { desk: Desk::connect(port)?, out: out.to_path_buf(), n: 0, fails: vec![] };
    let d = |w: &Walk, q: &str, p: f64| w.desk.cmd(q, p);

    println!("Market");
    d(&w, "do=symbol&s=TSLA", 0.8)?;
    let s = w.desk.state()?;
    let c = s["candles"].clone();
    w.check("symbol TSLA", s["symbol"].as_str() == Some("TSLA"));
    w.shot("market")?;
    let (cx, cy) = (f(&c["x"]) + f(&c["w"]) * 0.5, f(&c["y"]) + f(&c["h"]) * 0.5);

    let start = f(&c["start"]);
    d(&w, &format!("do=drag&x0={cx}&y0={cy}&x1={}&y1={cy}&steps=15", cx + 200.0), 1.2)?;
    let now = f(&w.desk.state()?["candles"]["start"]);
    w.check("drag pans the candles back", now < start - 5.0);

    let span = f(&w.desk.state()?["candles"]["span"]);
    d(&w, &format!("do=scroll&x={cx}&y={cy}&dy=-200"), 0.5)?;
    let now = f(&w.desk.state()?["candles"]["span"]);
    w.check("wheel down zooms out", now > span * 1.2);

    let lo = f(&w.desk.state()?["candles"]["lo"]);
    let ax = f(&c["x"]) + f(&c["w"]) + 30.0;
    d(&w, &format!("do=drag&x0={ax}&y0={cy}&x1={ax}&y1={}&steps=10", cy + 120.0), 0.5)?;
    let now = f(&w.desk.state()?["candles"]["lo"]);
    w.check("price axis drag stretches prices", now < lo - 1.0);
    w.shot("axis-stretched")?;

    d(&w, &format!("do=tap&x={cx}&y={cy}&count=2"), 1.0)?;
    let now = f(&w.desk.state()?["candles"]["span"]);
    w.check("double click resets the view", (now - span).abs() < span * 0.5);

    let (x0, x1) = (f(&c["x"]) + f(&c["w"]) * 0.2, f(&c["x"]) + f(&c["w"]) * 0.5);
    d(&w, &format!("do=drag&x0={x0}&y0={cy}&x1={x1}&y1={cy}&steps=10&shift=1"), 0.5)?;
    w.shot("selection")?;

    let s = w.desk.state()?;
    let pos: Vec<&Value> = s["level_tags_candles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| {
            let i = t["level"].as_u64().unwrap_or(u64::MAX) as usize;
            s["levels"][i]["tap"].as_str().is_some_and(|x| x.starts_with("Position"))
        })
        .collect();
    w.check("position levels drawn", !pos.is_empty());
    if let Some(t) = pos.first() {
        let (x, y) = (f(&t["x"]) + f(&t["w"]) / 2.0, f(&t["y"]) + f(&t["h"]) / 2.0);
        d(&w, &format!("do=hover&x={x}&y={y}"), 0.4)?;
        w.shot("level-detail")?;
        d(&w, &format!("do=tap&x={x}&y={y}"), 0.8)?;
        let opened = w.desk.state()?["windows"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|d| d["key"].as_str().is_some_and(|k| k.starts_with("position")));
        w.check("level click opens the position", opened);
        w.shot("position-window")?;
        w.desk.run("closeWindow", 0.3)?;
    }

    d(&w, &format!("do=tap&x={cx}&y={cy}&button=right"), 0.5)?;
    w.shot("symbol-menu")?;
    d(&w, "do=key&k=escape", 0.2)?;

    let pv = w.desk.state()?["pnf"].clone();
    let (px, py) = (f(&pv["x"]) + f(&pv["w"]) / 2.0, f(&pv["y"]) + f(&pv["h"]) / 2.0);
    let pstart = f(&pv["start"]);
    d(&w, &format!("do=drag&x0={px}&y0={py}&x1={}&y1={py}&steps=12", px + 150.0), 1.2)?;
    let now = f(&w.desk.state()?["pnf"]["start"]);
    w.check("drag pans the P&F", now < pstart - 3.0);
    let cell = f(&w.desk.state()?["pnf"]["cell"]);
    d(&w, &format!("do=scroll&x={px}&y={py}&dy=150"), 0.5)?;
    let now = f(&w.desk.state()?["pnf"]["cell"]);
    w.check("wheel up zooms the P&F in", now > cell);
    w.shot("pnf-zoomed")?;

    for k in ["left", "left", "right", "=", "-"] {
        d(&w, &format!("do=key&k={k}"), 0.2)?;
    }
    w.shot("keys")?;

    println!("Panels");
    for id in ["book", "bookOrders", "balance"] {
        w.desk.run(id, 0.6)?;
        w.shot(id)?;
    }
    d(&w, "do=key&k=escape", 0.2)?;

    println!("Windows");
    for id in WALK_WINDOWS {
        let ok = w.desk.run(id, 0.9)?;
        w.check(&format!("run {id}"), ok);
        w.shot(id)?;
        w.desk.run("closeWindow", 0.3)?;
    }

    println!("\n{} screenshots in {}; {} failed", w.n, out.display(), w.fails.len());
    for f in &w.fails {
        println!("  - {f}");
    }
    if !w.fails.is_empty() {
        bail!("{} checks failed", w.fails.len());
    }
    Ok(())
}

/// Chart modes and the desk, shot whole.
const SHOTS_WHOLE: &[(&str, Option<&str>)] = &[
    ("desk", None),
    ("both", Some("chartBoth")),
    ("candles", Some("chartCandles")),
    ("pnf", Some("chartPnf")),
];

/// The windows, each cut out of the desk by its rectangle.
const SHOTS_WINDOWS: &[&str] = &[
    "about",
    "agentsOn",
    "company",
    "diagnostics",
    "gallery",
    "kit",
    "layouts",
    "listsManager",
    "manual",
    "notices",
    "pnfGrid",
    "session",
    "settings",
    "whatsNew",
];

/// The PNG as a JPEG at a width (macOS `sips`), the PNG removed.
fn save_jpg(png: &Path, out: &Path, name: &str, width: u32) -> anyhow::Result<()> {
    let jpg = out.join(format!("{name}.jpg"));
    let ok = std::process::Command::new("sips")
        .args(["-s", "format", "jpeg", "-s", "formatOptions", "82", "--resampleWidth"])
        .arg(width.to_string())
        .arg(png)
        .arg("--out")
        .arg(&jpg)
        .stdout(std::process::Stdio::null())
        .status()?
        .success();
    anyhow::ensure!(ok, "sips failed on {}", png.display());
    std::fs::remove_file(png)?;
    println!("  {name}");
    Ok(())
}

/// `cargo xtask shots`: the site's Terminal screenshots. The desk and chart modes are shot
/// whole (1800 px wide); every other window is cut out of the desk by its rectangle from
/// `/state` (at most 1400 px wide). `only` limits it to some names.
pub fn shots(port: u16, out: &Path, only: &[String]) -> anyhow::Result<()> {
    std::fs::create_dir_all(out)?;
    let out = out.canonicalize()?;
    let desk = Desk::connect(port)?;
    let want = |n: &str| only.is_empty() || only.iter().any(|o| o == n);
    let tmp = out.join("_shot.png");
    if desk.state()?["console"].as_bool().unwrap_or(false) {
        desk.run("console", 0.5)?;
    }
    desk.cmd("do=symbol&s=META", 1.0)?;
    for (name, cmd) in SHOTS_WHOLE {
        if !want(name) {
            continue;
        }
        if let Some(c) = cmd {
            desk.run(c, 1.4)?;
        }
        desk.shot(&tmp, None)?;
        save_jpg(&tmp, &out, name, 1800)?;
    }
    desk.run("chartBoth", 1.0)?;
    for name in SHOTS_WINDOWS {
        if !want(name) {
            continue;
        }
        if !desk.run(name, 0.9)? {
            println!("  ? {name} (no such command)");
            continue;
        }
        let st = desk.state()?;
        let mut wins: Vec<&Value> = st["windows"].as_array().into_iter().flatten().collect();
        wins.sort_by(|a, b| f(&a["z"]).total_cmp(&f(&b["z"])));
        if let Some(w) = wins.last() {
            let o = &st["desk_origin"];
            let r = (f(&w["x"]) + f(&o["x"]), f(&w["y"]) + f(&o["y"]), f(&w["w"]), f(&w["h"]));
            desk.shot(&tmp, Some(r))?;
            save_jpg(&tmp, &out, name, ((r.2 * 2.0) as u32).min(1400))?;
        } else {
            // a panel or a page that is not a floating window: the whole desk
            desk.shot(&tmp, None)?;
            save_jpg(&tmp, &out, name, 1800)?;
        }
        desk.run("closeWindow", 0.3)?;
    }
    Ok(())
}
