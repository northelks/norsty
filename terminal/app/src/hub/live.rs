//! The live link: the feed's symbols, its events, and the account's changes told.

use super::*;

impl Hub {
    /// Starts the links: the feed and the account's status.
    pub fn connect(&mut self) {
        self.feed = Feed::start();
        self.rt_sent.clear();
        self.snap_at = 0;
        self.movers_at = 0;
        self.alpaca_rx = Some(crate::feed::data_of(&["status"]));
    }

    /// The user connected their own Alpaca paper, or went back to the demo: the market
    /// switches stores, so the app starts again on the other one.
    pub fn use_own_alpaca(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.own_alpaca = on;
        self.prefs.save();
        set_own_alpaca(on);
        cx.restart();
    }

    /// The account's changes into the bell, and as notices: none for the first report (the
    /// book as it was when the app started), one for many at once, else one each.
    pub(super) fn tell(&mut self, changes: Vec<Change>, first: bool, cx: &mut Context<Self>) {
        for c in &changes {
            self.note(c);
        }
        if first || changes.is_empty() {
            return;
        }
        if changes.len() > MANY_CHANGES {
            let opened = changes.iter().filter(|c| matches!(c, Change::PositionOpened(_))).count();
            let closed = changes.iter().filter(|c| matches!(c, Change::PositionClosed(_))).count();
            let symbols: Vec<String> = changes.iter().map(|c| change_text(c).3).collect();
            let mut unique = symbols;
            unique.sort();
            unique.dedup();
            let title = match (opened, closed) {
                (o, 0) if o > 0 => format!("{o} positions opened"),
                (0, c) if c > 0 => format!("{c} positions closed"),
                _ => format!("{} changes in the account", changes.len()),
            };
            cx.emit(HubEvent::Changes(title, unique.join(", ")));
            return;
        }
        for c in changes {
            cx.emit(HubEvent::Change(c));
        }
    }

    /// The Alpaca keys changed (Settings): ask again and restart the feed.
    pub fn relogin(&mut self) {
        self.feed = Feed::start();
        (self.positions_seen, self.orders_seen) = (false, false);
        self.rt_sent.clear();
        self.snap_at = 0;
        self.movers_at = 0;
        self.alpaca = None;
        self.alpaca_rx = Some(crate::feed::data_of(&["status"]));
    }

    /// The open list's realtime part (its top, at most 30).
    pub fn realtime(&self) -> Vec<String> {
        self.world
            .lists
            .get(self.list)
            .map(|l| {
                l.symbols
                    .iter()
                    .take(l.live.min(MAX_REALTIME))
                    .filter(|s| is_ticker(s))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn is_realtime(&self, s: &str) -> bool {
        self.world.realtime.iter().any(|x| x == s)
    }

    pub(super) fn sync_feed(&mut self) {
        let now = nt_data::now();
        let rt = self.realtime();
        let held: Vec<String> = self.world.positions.iter().map(|p| p.s.clone()).collect();
        let others: Vec<String> = self
            .world
            .lists
            .get(self.list)
            .map(|l| l.symbols.iter().skip(l.live.min(MAX_REALTIME)).cloned().collect())
            .unwrap_or_default();
        let Some(f) = self.feed.as_mut() else { return };
        if rt != self.rt_sent {
            f.send(&json!({"realtime": rt}));
            // A symbol new on the stream gets its history and a snapshot once.
            let new: Vec<String> =
                rt.iter().filter(|s| !self.rt_sent.contains(s)).cloned().collect();
            if !new.is_empty() {
                f.send(&json!({"snapshots": new}));
            }
            self.rt_sent = rt.clone();
        }
        if now - self.snap_at >= 120 {
            let mut all = rt;
            all.extend(others);
            all.extend(held);
            all.sort();
            all.dedup();
            if !all.is_empty() {
                f.send(&json!({"snapshots": all}));
            }
            self.snap_at = now;
        }
        if now - self.movers_at >= 60 {
            f.send(&json!({"movers": true}));
            self.movers_at = now;
        }
    }

    pub(super) fn on_feed(&mut self, event: nt_data::proto::feed::Event, cx: &mut Context<Self>) {
        use nt_data::proto::feed::Event;
        match event {
            Event::Trade { symbol, price, size, time } => {
                self.world.on_trade(&symbol, price, size, time);
            }
            Event::Bar { symbol, time, open, high, low, close, volume } => {
                self.world.on_bar(
                    &symbol,
                    nt_data::Bar { t: time, o: open, h: high, l: low, c: close, v: volume },
                );
            }
            Event::Snapshot(snapshot) => self.world.on_snapshot(&snapshot),
            Event::Account { account } => match serde_json::from_value(account) {
                Ok(account) => self.world.on_account(&account),
                Err(e) => eprintln!("feed: an account that does not read: {e}"),
            },
            Event::Positions { list } => {
                let list: Vec<nt_data::proto::paper::PaperPosition> =
                    serde_json::from_value(Value::Array(list)).unwrap_or_else(|e| {
                        eprintln!("feed: positions that do not read: {e}");
                        Vec::new()
                    });
                let changes = self.world.on_positions(&list);
                let first = !std::mem::replace(&mut self.positions_seen, true);
                self.tell(changes, first, cx);
            }
            Event::Orders { list } => {
                let list: Vec<nt_data::proto::paper::PaperOrder> =
                    serde_json::from_value(Value::Array(list)).unwrap_or_else(|e| {
                        eprintln!("feed: orders that do not read: {e}");
                        Vec::new()
                    });
                let changes = self.world.on_orders(&list);
                let first = !std::mem::replace(&mut self.orders_seen, true);
                self.tell(changes, first, cx);
            }
            Event::Movers { day, m15, volume } => {
                let gainers = |list: &[nt_data::proto::feed::Mover]| -> Vec<(String, f64)> {
                    list.iter().map(|m| (m.symbol.clone(), m.change.unwrap_or(0.0))).collect()
                };
                let active: Vec<(String, f64)> =
                    volume.iter().map(|a| (a.symbol.clone(), a.volume)).collect();
                self.world.movers = (gainers(&day), gainers(&m15), active);
                let sets = [
                    self.world.movers.0.clone(),
                    self.world.movers.1.clone(),
                    self.world.movers.2.clone(),
                ];
                for ((name, _), set) in AUTO_LISTS.iter().zip(sets) {
                    let syms: Vec<String> =
                        set.into_iter().map(|x| x.0).take(MAX_REALTIME * 2).collect();
                    for s in &syms {
                        self.world.ensure_symbol(s, "");
                    }
                    if let Some(l) = self.world.lists.iter_mut().find(|l| l.auto && l.name == *name)
                    {
                        l.live = syms.len().min(MAX_REALTIME);
                        l.symbols = syms;
                    }
                }
                self.snap_at = 0;
            }
            Event::Stream { state, detail, demo } => {
                self.world.stream = (state, detail);
                self.world.demo = demo.unwrap_or(false);
            }
            Event::Session { from } => {
                // The demo's day starts again with an empty account: its first book is quiet.
                self.world.on_session(from);
                (self.positions_seen, self.orders_seen) = (false, false);
            }
            Event::Realtime { symbols } => self.world.realtime = symbols,
            Event::Error { what, detail } => {
                self.world.logs.push(nt_data::LogLine {
                    t: nt_data::now(),
                    level: nt_data::Level::Warn,
                    target: "feed".into(),
                    job: String::new(),
                    text: format!("{what}: {detail}"),
                });
            }
        }
    }

    /// A change of the paper account as a notification of the bell.
    pub(super) fn note(&mut self, c: &Change) {
        let (kind, title, body, s) = change_text(c);
        self.world.notify(kind, &title, &body, Some(&s));
    }
}
