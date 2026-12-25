//! Commands: the palette, the command line, every command by id, the kill switch, and the state the control port reads.

use super::*;

impl Shell {
    pub(super) fn open_palette(
        &mut self,
        mode: PaletteMode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                    s.set_section(Section::Market, w, cx);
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
    pub(super) fn focus_market(&self, w: &mut Window, cx: &mut Context<Self>) {
        // Only what is drawn can hold the focus: a key pressed over a handle that is not on
        // the screen reaches nobody, the sections' own keys included.
        let f = match self.section {
            Section::Market => self.market.read(cx).focus.clone(),
            Section::Strategies | Section::Agents => self.focus.clone(),
        };
        w.focus(&f, cx);
    }

    /// The `:` line: `symbol AMD`, `tf 1H`, `open settings`, a command name.
    pub(super) fn run_line(&mut self, l: &str, w: &mut Window, cx: &mut Context<Self>) {
        let mut it = l.split_whitespace();
        let head = it.next().unwrap_or("");
        let rest: Vec<&str> = it.collect();
        match (head, rest.first().copied()) {
            ("symbol" | "s", Some(sym)) => {
                let sym = sym.to_uppercase();
                self.hub.update(cx, |h, cx| h.set_symbol(&sym, cx));
                self.set_section(Section::Market, w, cx);
            }
            ("tf" | "timeframe", Some(tf)) => {
                if let Some(tf) = crate::data::Tf::parse(tf) {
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
                    self.set_section(Section::Market, w, cx);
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
            "market" | "research" => self.set_section(Section::Market, w, cx),
            "strategies" => self.set_section(Section::Strategies, w, cx),
            "agents" => self.set_section(Section::Agents, w, cx),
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
            "strategyPanel" => self.hub.update(cx, |h, cx| {
                h.prefs.strategy_panel = !h.prefs.strategy_panel;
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
                            body: "Hide in the menu bar keeps the feed running; quit stops everything in this process.".into(),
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
                        body: "Halt every account: no new order goes out and waiting purchases are cancelled (the stops at the broker stay). Type KILL.".into(),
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
                self.set_section(Section::Market, w, cx);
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
                let g = self.market.read(cx).geo_c.get();
                self.snapshot(Some((g.x, g.y, g.w + 62.0, g.h + 60.0)), w, cx);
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
                    .join(format!("watchlist-{}.csv", ny_date(crate::data::now())));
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
            "frameTimes" => self.hub.update(cx, |h, cx| {
                h.prefs.frame_times = !h.prefs.frame_times;
                h.save();
                cx.notify();
            }),
            "about" | "feedback" | "manual" => self.open_place(id, w, cx),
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

    pub(super) fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn cycle_region(&mut self, d: isize, w: &mut Window, cx: &mut Context<Self>) {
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
        let levels: Vec<serde_json::Value> = m
            .levels_now
            .iter()
            .map(|l| json!({"price": l.price, "label": l.label, "tap": format!("{:?}", l.tap)}))
            .collect();
        let hits = |v: &std::rc::Rc<std::cell::RefCell<Vec<norsty_ui::charts::LevelHit>>>| -> Vec<serde_json::Value> { v.borrow().iter().map(|x| json!({"x": x.x, "y": x.y, "w": x.w, "h": x.h, "level": x.idx})).collect() };
        let wins: Vec<serde_json::Value> = self.desk.read(cx).wins.iter().map(|d| json!({"key": d.key.to_string(), "title": d.title.to_string(), "x": d.rect.x, "y": d.rect.y, "w": d.rect.w, "h": d.rect.h, "z": d.z})).collect();
        let b = w.bounds();
        let desk_o = self.desk.read(cx).area_origin();
        json!({
            "window": {"w": f32::from(b.size.width), "h": f32::from(b.size.height)},
            "symbol": h.symbol,
            "section": self.section.key(),
            "strategy": h.strategy,
            "agent": h.agent,
            "list": wv.lists.get(h.list).map(|l| l.name.clone()),
            "tf": m.tf.label(),
            "candles": {"x": gc.x, "y": gc.y, "w": gc.w, "h": gc.h, "lo": gc.lo, "hi": gc.hi, "start": m.cv.start, "span": m.cv.span},
            "levels": levels,
            "level_tags_candles": hits(&m.hits_c),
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
        let path =
            crate::prefs::dir().join("shots").join(format!("norsty-{}.png", crate::data::now()));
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

    /// The kill switch: `orders.halt` of every account (each order path refuses new orders;
    /// paper trading stops at its next look), or `orders.resume` of all.
    pub(super) fn halt(&mut self, on: bool, cx: &mut Context<Self>) {
        use norsty_proto::{methods, params};
        // Stop asks the broker to cancel orders: the window must not wait for it.
        let waiting = cx.background_executor().spawn(async move {
            let long = std::time::Duration::from_secs(30);
            if on {
                let reason = "the kill switch in the Terminal".to_owned();
                let all = params::Halt { accounts: params::Accounts::All, reason };
                crate::feed::call::<methods::OrdersHalt>(&all)
                    .recv_timeout(long)
                    .map_err(|e| e.to_string())
                    .and_then(|answer| Ok(halt_told(&answer?)))
            } else {
                let all = params::Resume { account: None, typed: "RESUME ALL".to_owned() };
                crate::feed::call::<methods::OrdersResume>(&all)
                    .recv_timeout(long)
                    .map_err(|e| e.to_string())
                    .and_then(|answer| answer.map(|_| "orders allowed again".to_owned()))
            }
        });
        cx.spawn(async move |this, cx| {
            let result = waiting.await;
            this.update(cx, |this, cx| this.halt_answered(on, result, cx))
        })
        .detach_and_log_err(cx);
    }

    fn halt_answered(&mut self, on: bool, result: Result<String, String>, cx: &mut Context<Self>) {
        match result {
            Ok(detail) => {
                self.halted = on;
                let title = if on {
                    self.kill_wave = Some(Instant::now());
                    "Halted"
                } else {
                    "Resumed"
                };
                let kind = if on { ToastKind::Important } else { ToastKind::Warn };
                self.toasts.update(cx, |t, cx| t.push(title, detail, kind, cx));
                cx.notify();
            }
            Err(e) => self.toasts.update(cx, |t, cx| {
                t.push("The kill switch did not take", e, ToastKind::Important, cx)
            }),
        }
    }
}

/// What Stop did, in words.
fn halt_told(halted: &norsty_proto::control::Halted) -> String {
    let cancelled: usize = halted.accounts.iter().map(|a| a.cancelled).sum();
    match halted.accounts.iter().find_map(|a| a.problem.as_ref()) {
        Some(problem) => {
            format!("no new order goes out, but waiting purchases may remain: {problem}")
        }
        None if cancelled > 0 => format!("no new order goes out; purchases cancelled: {cancelled}"),
        None => "no new order goes out".to_owned(),
    }
}
