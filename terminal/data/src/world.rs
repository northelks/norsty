//! The world the Terminal shows (2026-11-30: the real market only): symbols, quotes, bars
//! and the paper account as the feed and the local store report them. Nothing here
//! is simulated and there is no network code in this crate: the feed is a child process
//! and its events come in through [`World::on_trade`] and the other `on_*` methods.

use std::collections::HashMap;

use crate::cal;
use crate::market::{self, History};
use crate::models::*;

pub struct World {
    pub symbols: Vec<Symbol>,
    hist: HashMap<String, History>,
    /// Minute bars of the last sessions and today so far.
    minutes: HashMap<String, Vec<Bar>>,
    pub quotes: HashMap<String, Quote>,
    pub lists: Vec<WatchList>,
    pub positions: Vec<Position>,
    pub orders: Vec<Order>,
    pub trades: Vec<Trade>,
    pub agents: Vec<Agent>,
    pub advice: Vec<Advice>,
    pub strategies: Vec<Strategy>,
    pub runs: Vec<Run>,
    pub jobs: Vec<Job>,
    pub logs: Vec<LogLine>,
    pub health: Vec<Health>,
    pub llm: Vec<LlmCall>,
    pub notes: Vec<Notification>,
    pub tape: Vec<Event>,
    pub news: Vec<News>,
    pub calendar: Vec<CalEvent>,
    pub knowledge: Vec<Knowledge>,
    pub cash: f64,
    pub equity_hist: Vec<(i64, f64)>,
    pub venue: Venue,
    pub ticks: u64,
    next_note: u64,
    /// Bumped when bars change shape (a new bar), so views rebuild caches.
    pub bars_rev: u64,
    pub killed: bool,
    /// The real market (2026-11-30): symbols, quotes, bars and the paper account come from
    /// the feed and the local store; nothing is simulated.
    pub live: bool,
    /// The paper account as Alpaca last reported it.
    pub acct: Option<LiveAccount>,
    /// The market data stream: `live`, `reconnecting`, `error`, `off` or "" before the first word.
    pub stream: (String, String),
    /// The feed plays the synthetic demo market (stage D): its prices are no quotes.
    pub demo: bool,
    /// The symbols on the stream now (at most 30).
    pub realtime: Vec<String>,
    /// The day's movers by the feed: gainers, gainers of the last 15 minutes, by volume.
    pub movers: (Vec<(String, f64)>, Vec<(String, f64)>, Vec<(String, f64)>),
    orders_seen: bool,
}

/// The paper account (`GET /v2/account`).
#[derive(Debug, Clone, Default)]
pub struct LiveAccount {
    pub number: String,
    pub status: String,
    pub equity: f64,
    pub last_equity: f64,
    pub cash: f64,
    pub buying_power: f64,
    pub at: i64,
}

/// What changed in the paper account between two reports: orders made and filled,
/// positions opened and closed (the notifications).
#[derive(Debug, Clone)]
pub enum Change {
    OrderNew(Order),
    OrderFilled(Order),
    OrderCancelled(Order),
    PositionOpened(Position),
    PositionClosed(Position),
}

impl World {
    pub fn load_knowledge(&mut self) {
        let skills = crate::paths::skills();
        let mut k = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&skills) {
            for e in rd.flatten() {
                let p = e.path().join("SKILL.md");
                if let Ok(body) = std::fs::read_to_string(&p) {
                    let name = e.file_name().to_string_lossy().to_string();
                    let agents = self
                        .agents
                        .iter()
                        .filter(|a| a.skills.contains(&name))
                        .map(|a| a.name.clone())
                        .collect();
                    k.push(Knowledge {
                        path: format!("skills/{name}"),
                        title: name,
                        kind: "skill".into(),
                        body,
                        agents,
                    });
                }
            }
        }
        for a in &self.agents {
            k.push(Knowledge {
                path: format!("agents/{}.md", a.name),
                title: a.name.clone(),
                kind: "agent".into(),
                body: a.description.clone(),
                agents: vec![a.name.clone()],
            });
        }
        k.sort_by(|a, b| a.path.cmp(&b.path));
        self.knowledge = k;
    }

    pub fn px(&self, s: &str) -> f64 {
        self.quotes.get(s).map_or_else(
            || self.hist.get(s).and_then(|h| h.daily.last()).map_or(100.0, |b| b.c),
            |q| q.px,
        )
    }

    /// Whether a working order is a leg of a position's bracket (its stop or target), not an
    /// entry: the chart and the desk show it with the position.
    pub fn is_leg(&self, o: &Order) -> bool {
        self.positions.iter().any(|p| {
            p.s == o.s
                && ((p.qty > 0) == (o.side == Side::Sell))
                && ((o.px - p.stop).abs() < 1e-6 || (o.px - p.target).abs() < 1e-6)
        })
    }

    pub fn quote(&self, s: &str) -> Option<&Quote> {
        self.quotes.get(s)
    }

    pub fn symbol(&self, s: &str) -> Option<&Symbol> {
        self.symbols.iter().find(|x| x.s == s)
    }

    pub fn daily(&self, s: &str) -> &[Bar] {
        self.hist.get(s).map_or(&[], |h| &h.daily)
    }

    pub fn minutes(&self, s: &str) -> &[Bar] {
        self.minutes.get(s).map_or(&[], |m| m)
    }

    /// Bars of a frame. Daily includes today's forming bar from the minutes.
    pub fn bars(&self, s: &str, tf: Tf, ext: bool) -> Vec<Bar> {
        match tf {
            Tf::M1 => self
                .minutes(s)
                .iter()
                .filter(|b| ext || (570..960).contains(&cal::ny_minute(b.t)))
                .copied()
                .collect(),
            Tf::D1 => self.daily_with_today(s),
            Tf::W1 => market::weekly(&self.daily_with_today(s)),
            Tf::M5 | Tf::M15 | Tf::M30 | Tf::H1 | Tf::H4 => {
                market::aggregate(self.minutes(s), tf, ext)
            }
        }
    }

    fn daily_with_today(&self, s: &str) -> Vec<Bar> {
        let mut d = self.daily(s).to_vec();
        let last_day = d.last().map_or(0, |b| cal::ny_day(b.t));
        let today: Vec<&Bar> = self
            .minutes(s)
            .iter()
            .filter(|b| cal::ny_day(b.t) > last_day && (570..960).contains(&cal::ny_minute(b.t)))
            .collect();
        if let (Some(f), Some(l)) = (today.first(), today.last()) {
            d.push(Bar {
                t: cal::ny_at(cal::ny_day(f.t), 9, 30),
                o: f.o,
                h: today.iter().map(|b| b.h).fold(f64::MIN, f64::max),
                l: today.iter().map(|b| b.l).fold(f64::MAX, f64::min),
                c: l.c,
                v: today.iter().map(|b| b.v).sum(),
            });
        }
        d
    }

    pub fn reports(&self, s: &str) -> &[i64] {
        self.hist.get(s).map_or(&[], |h| &h.reports)
    }

    pub fn dividends(&self, s: &str) -> &[(i64, f64)] {
        self.hist.get(s).map_or(&[], |h| &h.dividends)
    }

    /// Splits as marks: (day, ratio).
    pub fn splits(&self, s: &str) -> Vec<(i64, f64)> {
        if s == "NVDA" { vec![(cal::days_from(2024, 6, 10), 10.0)] } else { vec![] }
    }

    pub fn news_for(&self, s: &str) -> Vec<&News> {
        self.news.iter().filter(|n| n.symbols.iter().any(|x| x == s)).collect()
    }

    pub fn mv(&self, p: &Position) -> f64 {
        p.qty as f64 * self.px(&p.s)
    }
    pub fn pl(&self, p: &Position) -> f64 {
        p.qty as f64 * (self.px(&p.s) - p.avg)
    }
    pub fn gross(&self) -> f64 {
        self.positions.iter().map(|p| self.mv(p).abs()).sum()
    }
    pub fn equity(&self) -> f64 {
        if let Some(a) = &self.acct {
            return a.equity;
        }
        self.cash + self.positions.iter().map(|p| self.mv(p)).sum::<f64>()
    }
    pub fn day_pl(&self) -> f64 {
        if let Some(a) = &self.acct {
            return a.equity - a.last_equity;
        }
        0.0
    }
    pub fn open_pl(&self) -> f64 {
        self.positions.iter().map(|p| self.pl(p)).sum()
    }
    pub fn account(&self) -> Account {
        let bp = self.acct.as_ref().map_or(2.0 * self.equity() - self.gross(), |a| a.buying_power);
        Account {
            equity: self.equity(),
            cash: self.cash,
            buying_power: bp,
            day_pl: self.day_pl(),
            open_pl: self.open_pl(),
            gross: self.gross(),
            history: self.equity_hist.clone(),
        }
    }
    pub fn working(&self) -> usize {
        self.orders.iter().filter(|o| o.status == OrderStatus::Working).count()
    }
    pub fn unread(&self) -> usize {
        self.notes.iter().filter(|n| !n.read).count()
    }

    /// A notification for the bell.
    pub fn notify(&mut self, kind: NoteKind, title: &str, body: &str, s: Option<&str>) {
        self.next_note += 1;
        self.notes.insert(
            0,
            Notification {
                id: self.next_note,
                t: now(),
                kind,
                title: title.into(),
                body: body.into(),
                read: false,
                symbol: s.map(Into::into),
            },
        );
        self.notes.truncate(200);
    }

    pub fn mark_read(&mut self) {
        for n in &mut self.notes {
            n.read = true;
        }
    }

    /// One second of the made-up market; nothing in the live world (its data comes in).
    /// The live world simulates nothing: a tick only counts.
    pub fn tick(&mut self) -> TickOut {
        self.ticks += 1;
        TickOut::default()
    }
}

/// An RFC 3339 time as epoch seconds, its offset applied.
fn seconds(text: Option<&str>) -> Option<i64> {
    text?.parse::<jiff::Timestamp>().ok().map(jiff::Timestamp::as_second)
}

impl World {
    /// The live world: empty until the feed and the store fill it.
    pub fn live() -> Self {
        let mut w = Self {
            symbols: Vec::new(),
            hist: HashMap::new(),
            minutes: HashMap::new(),
            quotes: HashMap::new(),
            lists: Vec::new(),
            positions: Vec::new(),
            orders: Vec::new(),
            trades: Vec::new(),
            agents: Vec::new(),
            advice: Vec::new(),
            strategies: Vec::new(),
            runs: Vec::new(),
            jobs: Vec::new(),
            logs: Vec::new(),
            health: Vec::new(),
            llm: Vec::new(),
            notes: Vec::new(),
            tape: Vec::new(),
            news: Vec::new(),
            calendar: Vec::new(),
            knowledge: Vec::new(),
            cash: 0.0,
            equity_hist: Vec::new(),
            venue: Venue::Paper,
            ticks: 0,
            next_note: 0,
            bars_rev: 0,
            killed: false,
            live: true,
            acct: None,
            stream: Default::default(),
            demo: false,
            realtime: Vec::new(),
            movers: Default::default(),
            orders_seen: false,
        };
        w.load_knowledge();
        w
    }

    /// A symbol joins the world (a watchlist, a position, a search).
    pub fn ensure_symbol(&mut self, s: &str, name: &str) {
        if let Some(x) = self.symbols.iter_mut().find(|x| x.s == s) {
            if x.name.is_empty() && !name.is_empty() {
                x.name = name.to_string();
            }
            return;
        }
        self.symbols.push(Symbol {
            s: s.into(),
            name: name.into(),
            exchange: String::new(),
            sector: String::new(),
            etf: false,
            beta: 1.0,
        });
        self.hist.insert(
            s.into(),
            market::History {
                daily: Vec::new(),
                reports: Vec::new(),
                dividends: Vec::new(),
                base_v: 0.0,
            },
        );
        self.quotes.insert(s.into(), Quote { s: s.into(), stale: true, ..Default::default() });
    }

    /// A trade from the stream: the price, and the forming minute bar.
    pub fn on_trade(&mut self, s: &str, px: f64, size: f64, t: f64) {
        let Some(q) = self.quotes.get_mut(s) else { return };
        q.px = px;
        q.t = t as i64;
        q.stale = false;
        q.high = if q.high > 0.0 { q.high.max(px) } else { px };
        q.low = if q.low > 0.0 { q.low.min(px) } else { px };
        q.volume += size;
        let minute = (t as i64) / 60 * 60;
        let m = self.minutes.entry(s.to_string()).or_default();
        match m.last_mut() {
            Some(b) if b.t == minute => {
                b.c = px;
                b.h = b.h.max(px);
                b.l = b.l.min(px);
                b.v += size;
            }
            Some(b) if b.t > minute => {}
            _ => {
                m.push(Bar { t: minute, o: px, h: px, l: px, c: px, v: size });
                self.bars_rev += 1;
            }
        }
    }

    /// The demo's session starts again: the minutes from `from` on go, so the replayed
    /// day builds its bars afresh.
    pub fn on_session(&mut self, from: i64) {
        for m in self.minutes.values_mut() {
            m.retain(|b| b.t < from);
        }
        self.bars_rev += 1;
    }

    /// A finished minute bar from the stream replaces the one the trades built.
    pub fn on_bar(&mut self, s: &str, b: Bar) {
        let m = self.minutes.entry(s.to_string()).or_default();
        match m.iter().rposition(|x| x.t <= b.t) {
            Some(i) if m[i].t == b.t => m[i] = b,
            Some(i) => m.insert(i + 1, b),
            None => m.insert(0, b),
        }
        self.bars_rev += 1;
    }

    /// A snapshot: the last price, the day so far and the previous close. A field that came
    /// replaces the one held, a zero too; a missing one keeps it.
    pub fn on_snapshot(&mut self, snapshot: &norsty_proto::feed::Snapshot) {
        use norsty_proto::feed::SnapshotTime;
        let s = snapshot.symbol.as_str();
        self.ensure_symbol(s, "");
        let Some(q) = self.quotes.get_mut(s) else { return };
        q.px = snapshot.price.unwrap_or(q.px);
        q.prev = snapshot.previous_close.unwrap_or(q.prev);
        q.open = snapshot.open.unwrap_or(q.open);
        q.high = snapshot.high.unwrap_or(q.high);
        q.low = snapshot.low.unwrap_or(q.low);
        q.volume = snapshot.volume.unwrap_or(q.volume);
        q.bid = snapshot.bid.unwrap_or(q.bid);
        q.ask = snapshot.ask.unwrap_or(q.ask);
        if let Some(previous) = snapshot.previous_volume {
            q.rvol = q.volume / previous.max(1.0);
        }
        let time = match &snapshot.time {
            Some(SnapshotTime::Seconds(t)) => Some(*t),
            Some(SnapshotTime::Text(text)) => seconds(Some(text)),
            None => None,
        };
        q.t = time.unwrap_or(q.t);
        q.stale = false;
    }

    /// The account report.
    pub fn on_account(&mut self, a: &norsty_proto::paper::PaperAccount) {
        self.acct = Some(LiveAccount {
            number: a.account_number.clone(),
            status: a.status.clone(),
            equity: a.equity.unwrap_or(0.0),
            last_equity: a.last_equity.unwrap_or(0.0),
            cash: a.cash.unwrap_or(0.0),
            buying_power: a.buying_power.unwrap_or(0.0),
            at: now(),
        });
        self.cash = a.cash.unwrap_or(0.0);
        self.killed = a.trading_blocked;
    }

    /// The positions report; returns the positions opened and closed since the last one.
    pub fn on_positions(&mut self, list: &[norsty_proto::paper::PaperPosition]) -> Vec<Change> {
        let mut next = Vec::new();
        for p in list {
            let s = p.symbol.as_str();
            if s.is_empty() {
                continue;
            }
            let qty = p.qty.unwrap_or(0.0) as i64;
            self.ensure_symbol(s, "");
            if let Some(q) = self.quotes.get_mut(s)
                && (q.px <= 0.0 || q.stale)
            {
                q.px = p.current_price.unwrap_or(q.px);
                q.prev = p.lastday_price.unwrap_or(q.prev);
            }
            let old = self.positions.iter().find(|x| x.s == s);
            next.push(Position {
                s: s.into(),
                qty,
                avg: p.avg_entry_price.unwrap_or(0.0),
                stop: old.map_or(0.0, |o| o.stop),
                target: old.map_or(0.0, |o| o.target),
                by: old.map_or_else(String::new, |o| o.by.clone()),
                opened: old.map_or(now(), |o| o.opened),
                strategy: old.map_or_else(String::new, |o| o.strategy.clone()),
            });
        }
        // Stops and targets from the open orders of the position's other side.
        for p in &mut next {
            for o in self.orders.iter().filter(|o| {
                o.s == p.s
                    && o.status == OrderStatus::Working
                    && ((p.qty > 0) == (o.side == Side::Sell))
            }) {
                match o.kind {
                    OrderKind::Stop | OrderKind::StopLimit | OrderKind::Trailing => p.stop = o.px,
                    OrderKind::Limit => p.target = o.px,
                    OrderKind::Market | OrderKind::Bracket => {}
                }
            }
        }
        let mut out = Vec::new();
        if self.acct.is_some() {
            for p in &next {
                if !self.positions.iter().any(|x| x.s == p.s) {
                    out.push(Change::PositionOpened(p.clone()));
                }
            }
            for p in &self.positions {
                if !next.iter().any(|x| x.s == p.s) {
                    out.push(Change::PositionClosed(p.clone()));
                }
            }
        }
        self.positions = next;
        out
    }

    /// The orders report (newest first); returns orders new, filled and cancelled since the
    /// last one (nothing on the first report).
    pub fn on_orders(&mut self, list: &[norsty_proto::paper::PaperOrder]) -> Vec<Change> {
        let first = !self.orders_seen;
        let mut next = Vec::new();
        for o in list {
            let s = o.symbol.as_str();
            if s.is_empty() {
                continue;
            }
            let kind = match o.kind.as_deref() {
                Some("market") => OrderKind::Market,
                Some("stop") => OrderKind::Stop,
                Some("stop_limit") => OrderKind::StopLimit,
                Some("trailing_stop") => OrderKind::Trailing,
                _ if o.order_class.as_deref() == Some("bracket") => OrderKind::Bracket,
                _ => OrderKind::Limit,
            };
            let status = match o.status.as_deref() {
                Some("filled") => OrderStatus::Filled,
                Some("canceled" | "expired" | "replaced" | "done_for_day") => {
                    OrderStatus::Cancelled
                }
                Some("rejected" | "suspended") => OrderStatus::Rejected,
                _ => OrderStatus::Working,
            };
            let px = o.limit_price.or(o.stop_price).or(o.filled_avg_price).unwrap_or(0.0);
            let placed = seconds(o.created_at.as_deref()).unwrap_or(0);
            let filled_at = seconds(o.filled_at.as_deref());
            let mut path = vec![(placed, "created".to_string(), o.client_order_id.clone())];
            if let Some(t) = filled_at {
                path.push((
                    t,
                    "filled".into(),
                    format!(
                        "{} @ {}",
                        o.filled_qty.unwrap_or(0.0),
                        o.filled_avg_price.unwrap_or(0.0)
                    ),
                ));
            }
            if let Some(t) = seconds(o.canceled_at.as_deref()) {
                path.push((t, "cancelled".into(), String::new()));
            }
            next.push(Order {
                id: o.id.clone(),
                s: s.into(),
                side: if o.side == "buy" { Side::Buy } else { Side::Sell },
                kind,
                qty: o.qty.unwrap_or(0.0) as i64,
                px,
                stop: o.stop_price,
                target: None,
                by: o.client_order_id.clone(),
                status,
                placed,
                filled_at,
                fill_px: o.filled_avg_price,
                note: format!(
                    "{} · {}",
                    o.time_in_force.as_deref().unwrap_or(""),
                    o.status.as_deref().unwrap_or("")
                ),
                venue: Venue::Paper,
                path,
            });
        }
        let mut out = Vec::new();
        if !first {
            for o in &next {
                match self.orders.iter().find(|x| x.id == o.id) {
                    None if o.status == OrderStatus::Working => {
                        out.push(Change::OrderNew(o.clone()))
                    }
                    None if o.status == OrderStatus::Filled => {
                        out.push(Change::OrderFilled(o.clone()))
                    }
                    Some(x)
                        if x.status != OrderStatus::Filled && o.status == OrderStatus::Filled =>
                    {
                        out.push(Change::OrderFilled(o.clone()))
                    }
                    Some(x)
                        if x.status == OrderStatus::Working
                            && o.status == OrderStatus::Cancelled =>
                    {
                        out.push(Change::OrderCancelled(o.clone()))
                    }
                    _ => {}
                }
            }
        }
        self.orders_seen = true;
        self.orders = next;
        out
    }

    /// Bars of a symbol from the store (daily and minutes), keeping the stream's newer minutes.
    pub fn put_bars(&mut self, s: &str, daily: Vec<Bar>, minutes: Vec<Bar>) {
        self.ensure_symbol(s, "");
        if let Some(h) = self.hist.get_mut(s)
            && !daily.is_empty()
        {
            h.daily = daily;
        }
        let last_stored = minutes.last().map_or(0, |b| b.t);
        let newer: Vec<Bar> = self
            .minutes
            .get(s)
            .map(|m| m.iter().filter(|b| b.t > last_stored).copied().collect())
            .unwrap_or_default();
        let mut m = minutes;
        m.extend(newer);
        if !m.is_empty() {
            self.minutes.insert(s.to_string(), m);
        }
        if let Some(q) = self.quotes.get_mut(s)
            && q.px <= 0.0
            && let Some(b) = self
                .minutes
                .get(s)
                .and_then(|m| m.last())
                .or_else(|| self.hist.get(s).and_then(|h| h.daily.last()))
        {
            q.px = b.c;
            q.t = b.t;
        }
        self.bars_rev += 1;
    }

    /// Whether the store's bars of a symbol are in.
    pub fn has_bars(&self, s: &str) -> bool {
        self.hist.get(s).is_some_and(|h| !h.daily.is_empty())
            || self.minutes.get(s).is_some_and(|m| !m.is_empty())
    }
}

/// What a tick changed that the views may animate.
#[derive(Debug, Default, Clone)]
pub struct TickOut {
    pub new_bar: bool,
    pub fills: Vec<String>,
    pub thought: Option<(String, String)>,
    pub proposal: Option<String>,
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use norsty_proto::feed::{Snapshot, SnapshotTime};
    use norsty_proto::paper::PaperOrder;

    fn snapshot(bid: Option<f64>) -> Snapshot {
        Snapshot {
            symbol: "AAPL".into(),
            price: Some(100.0),
            previous_close: Some(99.0),
            open: None,
            high: None,
            low: None,
            volume: Some(0.0),
            previous_volume: None,
            bid,
            ask: None,
            time: Some(SnapshotTime::Text("2026-12-15T10:00:00-05:00".into())),
        }
    }

    /// `fo()` read an honest zero as missing: a bid that fell to 0 kept the old one.
    #[test]
    fn a_zero_in_a_snapshot_replaces_what_was_held() {
        let mut world = World::live();
        world.on_snapshot(&snapshot(Some(10.0)));
        world.on_snapshot(&snapshot(Some(0.0)));
        let quote = &world.quotes["AAPL"];
        assert_eq!(quote.bid, 0.0);
        assert_eq!(quote.volume, 0.0);
        // A missing field keeps what was held.
        world.on_snapshot(&snapshot(None));
        assert_eq!(world.quotes["AAPL"].bid, 0.0);
        assert_eq!(world.quotes["AAPL"].prev, 99.0);
    }

    /// The hand parser dropped the offset: 10:00 in New York is 15:00 UTC.
    #[test]
    fn times_keep_their_offset() {
        let mut world = World::live();
        world.on_snapshot(&snapshot(None));
        let fifteen_utc = cal::days_from(2026, 12, 15) * 86_400 + 15 * 3600;
        assert_eq!(world.quotes["AAPL"].t, fifteen_utc);
        let order = PaperOrder {
            symbol: "AAPL".into(),
            side: "buy".into(),
            stop_price: Some(0.0),
            created_at: Some("2026-12-15T15:00:00.123456Z".into()),
            ..PaperOrder::default()
        };
        world.on_orders(&[order]);
        assert_eq!(world.orders[0].placed, fifteen_utc);
        assert_eq!(world.orders[0].stop, Some(0.0));
    }
}
