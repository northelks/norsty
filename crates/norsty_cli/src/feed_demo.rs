//! `norsty feed` on a demo store (stage D1): the session of `demo::TODAY` played at real
//! speed in the live feed's protocol, so the Terminal moves with no account and no network.
//! The play starts at 11:00 New York (the charts have the morning) and runs on the wall
//! clock; at the end of the after-hours it starts again with a `session` event, on which
//! the Terminal drops the day's minutes. Trades are drawn along each minute's own bar
//! (open, its nearer extreme, the other one, close), so the finished bar the feed then
//! sends agrees with what the trades built. The programs that passed every gate trade it
//! through the real order path against the demo's broker (D4), from an empty account each
//! played day.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use norsty_data::pq;
use serde_json::{Value, json};

use crate::feed::emit;

const MAX_REALTIME: usize = 30;
/// Where the play starts, New York time on the played day.
const START: (i8, i8) = (11, 0);

/// A price to the cent, as a trade prints.
fn cents(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

#[derive(Clone, Copy)]
struct Minute {
    t: i64,
    o: f64,
    h: f64,
    l: f64,
    c: f64,
    v: f64,
    regular: bool,
}

impl Minute {
    /// The price `f` (0..1) of the way through the minute.
    fn at(&self, f: f64) -> f64 {
        let (first, second) = if (self.h - self.o).abs() < (self.o - self.l).abs() {
            (self.h, self.l)
        } else {
            (self.l, self.h)
        };
        let lerp = |a: f64, b: f64, x: f64| a + (b - a) * x.clamp(0.0, 1.0);
        match f {
            f if f < 1.0 / 3.0 => lerp(self.o, first, f * 3.0),
            f if f < 2.0 / 3.0 => lerp(first, second, f * 3.0 - 1.0),
            f => lerp(second, self.c, f * 3.0 - 2.0),
        }
    }

    fn bar(&self, symbol: &str) -> Value {
        json!({"k": "b", "s": symbol, "t": self.t, "o": self.o, "h": self.h, "l": self.l, "c": self.c, "v": self.v})
    }
}

struct Day {
    minutes: HashMap<String, Vec<Minute>>,
    /// The previous close and volume of each symbol.
    prev: HashMap<String, (f64, f64)>,
    from: i64,
    to: i64,
    start: i64,
}

impl Day {
    fn load(data: &Path) -> anyhow::Result<Self> {
        let today: jiff::civil::Date = serde_json::from_slice::<Value>(
            &std::fs::read(data.join("meta/demo.json")).context("meta/demo.json")?,
        )?["today"]
            .as_str()
            .context("the demo has no played day: build it again (norsty data demo)")?
            .parse()?;
        let f = pq::read(&data.join(norsty_data::demo::TODAY), None, &[])?;
        let (s, t, session) = (f.strs("symbol"), f.i64s("ts"), f.strs("session"));
        let price = |k: &str| -> Vec<f64> {
            f.i64s(k).into_iter().map(|x| x.map_or(f64::NAN, |x| x as f64 / 1e4)).collect()
        };
        let (o, h, l, c) = (price("o"), price("h"), price("l"), price("c"));
        let v = f.i64s("v");
        let mut minutes: HashMap<String, Vec<Minute>> = HashMap::new();
        for i in 0..f.len() {
            let (Some(sym), Some(t)) = (&s[i], t[i]) else { continue };
            minutes.entry(sym.clone()).or_default().push(Minute {
                t,
                o: o[i],
                h: h[i],
                l: l[i],
                c: c[i],
                v: v[i].unwrap_or(0) as f64,
                regular: session[i].as_deref() == Some("rth"),
            });
        }
        minutes.values_mut().for_each(|m| m.sort_by_key(|x| x.t));
        let all = minutes.values().flatten();
        let from = all.clone().map(|m| m.t).min().context("the played day has no minutes")?;
        let to = all.map(|m| m.t).max().unwrap_or(from) + 60;
        let daily = pq::read(
            &data.join("bars/tf=1440/daily.parquet"),
            Some(&["symbol", "ts", "c", "v"]),
            &[],
        )?;
        let (ds, dt, dc, dv) =
            (daily.strs("symbol"), daily.i64s("ts"), daily.f64s("c"), daily.f64s("v"));
        let mut last: HashMap<String, (i64, f64, f64)> = HashMap::new();
        for i in 0..daily.len() {
            let (Some(sym), Some(t), Some(c)) = (&ds[i], dt[i], dc[i]) else { continue };
            let e = last.entry(sym.clone()).or_insert((t, c, dv[i].unwrap_or(0.0)));
            if t > e.0 {
                *e = (t, c, dv[i].unwrap_or(0.0));
            }
        }
        let prev = last.into_iter().map(|(s, (_, c, v))| (s, (c, v))).collect();
        let start = norsty_core::time::ny_at(today, START.0, START.1).clamp(from, to - 60);
        Ok(Self { minutes, prev, from, to, start })
    }

    /// The minutes of `symbol` that finished before `t`.
    fn done<'a>(&'a self, symbol: &str, t: i64) -> impl Iterator<Item = &'a Minute> {
        self.minutes.get(symbol).into_iter().flatten().take_while(move |m| m.t + 60 <= t)
    }

    /// The minute of `symbol` that holds `t`.
    fn current(&self, symbol: &str, t: i64) -> Option<&Minute> {
        self.minutes.get(symbol)?.iter().find(|m| m.t <= t && t < m.t + 60)
    }

    /// The last price of `symbol` at `t` (seconds, with a fraction).
    fn price(&self, symbol: &str, t: f64) -> Option<f64> {
        let whole = t.floor() as i64;
        match self.current(symbol, whole) {
            Some(m) => Some(m.at((t - m.t as f64) / 60.0)),
            None => self.done(symbol, whole).last().map(|m| m.c),
        }
    }

    fn snapshot(&self, symbol: &str, t: f64) -> Value {
        let regular: Vec<&Minute> = self.done(symbol, t as i64).filter(|m| m.regular).collect();
        let (prev, prev_vol) = self.prev.get(symbol).copied().unwrap_or((f64::NAN, 0.0));
        json!({
            "k": "snap", "s": symbol, "px": self.price(symbol, t).map(cents), "prev": prev,
            "open": regular.first().map(|m| m.o),
            "high": regular.iter().map(|m| m.h).reduce(f64::max),
            "low": regular.iter().map(|m| m.l).reduce(f64::min),
            "vol": regular.iter().map(|m| m.v).sum::<f64>(), "prev_vol": prev_vol, "t": t as i64,
        })
    }

    fn movers(&self, t: f64) -> Value {
        let whole = t as i64;
        let mut day = Vec::new();
        let mut m15 = Vec::new();
        let mut volume = Vec::new();
        for symbol in self.minutes.keys() {
            let Some(px) = self.price(symbol, t).map(cents) else { continue };
            if let Some((prev, _)) = self.prev.get(symbol) {
                day.push((symbol, px / prev - 1.0, px));
            }
            let done: Vec<&Minute> = self.done(symbol, whole).collect();
            if let Some(first) = done.iter().rev().nth(14) {
                m15.push((symbol, px / first.o - 1.0, px));
            }
            volume.push((symbol, done.iter().map(|m| m.v).sum::<f64>()));
        }
        day.sort_by(|a, b| b.1.total_cmp(&a.1));
        m15.sort_by(|a, b| b.1.total_cmp(&a.1));
        volume.sort_by(|a, b| b.1.total_cmp(&a.1));
        let changes = |v: Vec<(&String, f64, f64)>| -> Vec<Value> {
            v.into_iter()
                .take(20)
                .map(|(s, chg, px)| json!({"s": s, "chg": chg, "px": px}))
                .collect()
        };
        json!({
            "k": "movers", "day": changes(day), "m15": changes(m15),
            "volume": volume.into_iter().take(20).map(|(s, v)| json!({"s": s, "v": v})).collect::<Vec<_>>(),
        })
    }
}

/// The demo's daily bars with today's bar as played so far: what the trading agent reads.
struct DemoMarket {
    inner: crate::programs_cmd::StoreMarket,
    /// Symbol → today's bar so far, at the played day's New York midnight.
    today: std::sync::Mutex<HashMap<String, (i64, norsty_pnf::Bar)>>,
}

impl norsty_programs::Market for DemoMarket {
    fn universe(&self) -> Result<Vec<String>, String> {
        self.inner.universe()
    }

    fn daily(&self, symbol: &str) -> Result<norsty_programs::Series, String> {
        let mut series = self.inner.daily(symbol)?;
        let today = self.today.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((t, bar)) = today.get(symbol)
            && series.times.last().is_none_or(|last| last < t)
        {
            series.times.push(*t);
            series.bars.push(*bar);
        }
        Ok(series)
    }
}

/// The autonomous mode on the demo (stage D4): the programs that passed every gate trade the
/// fifty through the real order path, against [`DemoBroker`]. Its state lives in a session
/// folder that starts empty with each played day.
struct Trading {
    rt: tokio::runtime::Runtime,
    path: norsty_orders::OrderPath<crate::demo_broker::DemoBroker>,
    market: DemoMarket,
    store: norsty_programs::Store,
    switch: norsty_programs::autonomy::Switch,
    session: std::path::PathBuf,
    data: std::path::PathBuf,
    midnight: i64,
}

impl Trading {
    const CAPITAL: f64 = 100_000.0;

    /// What each position carried into the day has made or lost at the opening price:
    /// two in loss, the rest in profit.
    const CARRIED: [f64; 6] = [1234.0, -349.0, 862.0, 2105.0, -518.0, 417.0];
    /// About what one carried position is worth.
    const CARRIED_SIZE: f64 = 12_000.0;

    /// The positions the account holds from before the played day, on the first stocks
    /// that have a price at the day's start.
    fn carried(day: &Day) -> Vec<crate::demo_broker::Carried> {
        let start = day.start as f64;
        norsty_data::demo::stocks()
            .into_iter()
            .filter_map(|symbol| Some((symbol, day.price(symbol, start)?)))
            .filter(|(_, price)| *price > 1.0)
            .zip(Self::CARRIED)
            .map(|((symbol, price), made)| {
                let price = cents(price);
                let qty = (Self::CARRIED_SIZE / price).round().max(1.0);
                let entry = cents(price - made / qty);
                let stop = cents(entry.min(price) * 0.95);
                // Twice the first risk, and never closer than 5% above the opening price.
                let target = cents((entry + 2.0 * (entry - stop)).max(price * 1.05));
                crate::demo_broker::Carried {
                    symbol: symbol.to_owned(),
                    qty,
                    entry,
                    stop,
                    target,
                    price,
                }
            })
            .collect()
    }

    fn start(data: &Path, day: &Day, midnight: i64) -> anyhow::Result<Self> {
        let session = data.join("lab").join("demo-session");
        if session.exists() {
            std::fs::remove_dir_all(&session)?;
        }
        std::fs::create_dir_all(&session)?;
        let account = norsty_orders::AccountConf::new(
            &session,
            "demo",
            norsty_orders::Venue::Emu,
            norsty_orders::Limits::emu(),
        );

        let path = norsty_orders::OrderPath::new(
            account,
            crate::demo_broker::DemoBroker::with_carried(
                Self::CAPITAL,
                &Self::carried(day),
                // Bought on the day before.
                midnight - 86_400 + 15 * 3600,
            ),
        )?;
        let symbols = norsty_data::demo::stocks().into_iter().map(str::to_owned).collect();
        Ok(Self {
            rt: tokio::runtime::Builder::new_current_thread().enable_all().build()?,
            path,
            market: DemoMarket {
                inner: crate::programs_cmd::StoreMarket::new(data),
                today: std::sync::Mutex::default(),
            },
            store: norsty_programs::Store::open(&crate::programs_cmd::store_path(data))?,
            switch: norsty_programs::autonomy::Switch {
                on: true,
                account: "demo".into(),
                capital: Self::CAPITAL,
                symbols,
                by: "the demo".into(),
                at_ms: 0,
            },
            session,
            data: data.to_path_buf(),
            midnight,
        })
    }

    /// One look of the trading agent at the played moment `t`.
    fn look(&self, day: &Day, t: f64) -> Vec<Value> {
        let whole = t as i64;
        let mut today = HashMap::new();
        let mut prices = std::collections::BTreeMap::new();
        for symbol in day.minutes.keys() {
            let regular: Vec<&Minute> = day.done(symbol, whole).filter(|m| m.regular).collect();
            if let (Some(first), Some(px)) = (regular.first(), day.price(symbol, t)) {
                let high = regular.iter().map(|m| m.h).fold(px, f64::max);
                let low = regular.iter().map(|m| m.l).fold(px, f64::min);
                today.insert(
                    symbol.clone(),
                    (self.midnight, norsty_pnf::Bar { open: first.o, high, low, close: px }),
                );
            }
            if let Some(px) = day.price(symbol, t) {
                prices.insert(symbol.clone(), cents(px));
            }
        }
        *self.market.today.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = today;
        if let Err(e) = self.follow_halt() {
            return vec![json!({ "error": format!("the halt: {e}") })];
        }
        let broker = self.path.broker();
        broker.tick(whole * 1000, &prices);
        let gatekeeper =
            norsty_programs::gatekeeper::Gatekeeper::new(HashMap::new(), BTreeSet::new());
        match self.rt.block_on(norsty_programs::autonomy::step(
            &self.path,
            &self.market,
            &self.store,
            &gatekeeper,
            &self.switch,
            &self.session,
            whole * 1000,
            broker.day_pnl(),
        )) {
            Ok(actions) => actions,
            Err(e) => vec![json!({ "error": e })],
        }
    }

    /// The demo account's kill switch (`norsty halt --all`, the Terminal's HALT) lives in
    /// the store's `orders/demo`; the session's account follows it at every look.
    fn follow_halt(&self) -> std::io::Result<()> {
        let stable = self.data.join("orders").join("demo").join("HALT");
        let here = self.path.account.halt_file();
        match (stable.is_file(), here.is_file()) {
            (true, false) => {
                if let Some(dir) = here.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::copy(&stable, &here).map(|_| ())
            }
            (false, true) => std::fs::remove_file(&here),
            (true, true) | (false, false) => Ok(()),
        }
    }

    /// The account, positions and orders events at the played moment's prices.
    fn report(&self, day: &Day, t: f64) {
        let prices =
            day.minutes.keys().filter_map(|s| Some((s.clone(), cents(day.price(s, t)?)))).collect();
        self.path.broker().tick((t as i64) * 1000, &prices);
        let (account, positions, orders) = self.path.broker().report();
        emit(&json!({"k": "account", "account": account}));
        emit(&json!({"k": "positions", "list": positions}));
        emit(&json!({"k": "orders", "list": orders}));
    }
}

fn commands() -> Receiver<Value> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        use std::io::BufRead;
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(v) = serde_json::from_str::<Value>(&line)
                && tx.send(v).is_err()
            {
                break;
            }
        }
        // The Terminal quit.
        std::process::exit(0);
    });
    rx
}

pub fn run(data: &Path) -> anyhow::Result<()> {
    let day = Day::load(data)?;
    let rx = commands();
    let midnight = norsty_core::time::ny_at(norsty_core::time::ny_date(day.from), 0, 0);
    // No program through every gate, or no store yet: the market plays without trading.
    let start_trading = || match Trading::start(data, &day, midnight) {
        Ok(t) => Some(t),
        Err(e) => {
            emit(&json!({"k": "error", "what": "demo trading", "detail": e.to_string()}));
            None
        }
    };
    let mut trading = start_trading();
    let mut looked = 0i64;
    let mut reported = Instant::now() - Duration::from_secs(3);
    emit(
        &json!({"k": "stream", "state": "live", "detail": "demo: a synthetic session", "demo": true}),
    );
    let began = Instant::now();
    let length = (day.to - day.from) as f64;
    let play = |elapsed: f64| day.from as f64 + ((day.start - day.from) as f64 + elapsed) % length;
    let mut on: BTreeSet<String> = BTreeSet::new();
    let mut sent_to = day.start / 60 * 60;
    let mut last_t = play(0.0);
    let mut last_trade = Instant::now() - Duration::from_secs(1);
    loop {
        let t = play(began.elapsed().as_secs_f64());
        if t < last_t {
            // The day ran out and starts again: the Terminal drops its minutes.
            emit(&json!({"k": "session", "from": day.from}));
            sent_to = day.from;
            drop(trading.take());
            trading = start_trading();
            looked = 0;
            for s in &on {
                day.done(s, t as i64).for_each(|m| emit(&m.bar(s)));
            }
        }
        last_t = t;
        let minute = (t as i64) / 60 * 60;
        if minute > sent_to {
            for s in &on {
                day.done(s, minute).filter(|m| m.t >= sent_to).for_each(|m| emit(&m.bar(s)));
            }
            sent_to = minute;
        }
        if last_trade.elapsed() >= Duration::from_millis(1000) {
            last_trade = Instant::now();
            for s in &on {
                if let (Some(m), Some(p)) = (day.current(s, t as i64), day.price(s, t)) {
                    emit(
                        &json!({"k": "t", "s": s, "p": cents(p), "z": (m.v / 60.0).round(), "t": t}),
                    );
                }
            }
        }
        while let Ok(cmd) = rx.try_recv() {
            let list = |k: &str| -> Vec<String> {
                cmd[k]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(str::to_uppercase))
                    .collect()
            };
            if cmd.get("realtime").is_some() {
                let want: BTreeSet<String> = list("realtime")
                    .into_iter()
                    .filter(|s| day.minutes.contains_key(s))
                    .take(MAX_REALTIME)
                    .collect();
                for s in want.difference(&on) {
                    day.done(s, minute).for_each(|m| emit(&m.bar(s)));
                }
                on = want;
                emit(&json!({"k": "realtime", "symbols": on}));
            }
            if cmd.get("snapshots").is_some() {
                for s in list("snapshots").iter().filter(|s| day.minutes.contains_key(*s)) {
                    emit(&day.snapshot(s, t));
                }
            }
            if cmd.get("movers").is_some() {
                emit(&day.movers(t));
            }
        }
        // The trading agent's look comes after the Terminal's commands: the first one replays
        // every program over the fifty names, and the stream must not wait for it.
        if let Some(tr) = &trading {
            // The trading agent looks once a played minute.
            if minute > looked {
                looked = minute;
                for action in tr.look(&day, t) {
                    if action.get("error").is_some() {
                        emit(
                            &json!({"k": "error", "what": "demo trading", "detail": action["error"]}),
                        );
                    }
                }
            }
            if reported.elapsed() >= Duration::from_secs(3) {
                reported = Instant::now();
                tr.report(&day, t);
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
