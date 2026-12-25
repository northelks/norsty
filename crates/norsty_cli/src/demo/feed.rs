//! The feed on a demo store (stage D1): the session of `demo::TODAY` played at real
//! speed in the live feed's protocol, so the Terminal moves with no account and no network.
//! The play starts at 11:00 New York (the charts have the morning) and runs on the wall
//! clock; at the end of the after-hours it starts again with a `session` event, on which
//! the Terminal drops the day's minutes. Trades are drawn along each minute's own bar
//! (open, its nearer extreme, the other one, close), so the finished bar the feed then
//! sends agrees with what the trades built. The momentum strategy trades it
//! through the real order path against the demo's broker, anew each played day.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use norsty_data::demo::PLAY_FROM;
use norsty_data::pq;
use norsty_proto::feed::{Active, Event, Mover, Snapshot};
use serde_json::Value;

use crate::serve::feed::{Command, Events};
use crate::serve::live::{MAX_REALTIME, tickers};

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

    fn bar(&self, symbol: &str) -> Event {
        Event::Bar {
            symbol: symbol.to_owned(),
            time: self.t,
            open: self.o,
            high: self.h,
            low: self.l,
            close: self.c,
            volume: self.v,
        }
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
        let store = norsty_data::Store::open(data);
        let mut prev = HashMap::new();
        for symbol in minutes.keys() {
            use norsty_data::{Adjust::Raw, SessionSel::Rth};
            let last = store.bars(symbol, "1d", None, None, Some(1), Rth, Raw)?;
            if let (Some(close), Some(volume)) = (last.c.last(), last.v.last()) {
                prev.insert(symbol.clone(), (*close, *volume));
            }
        }
        let start =
            norsty_market::time::ny_at(today, PLAY_FROM.0, PLAY_FROM.1).clamp(from, to - 60);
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

    fn snapshot(&self, symbol: &str, t: f64) -> Event {
        let regular: Vec<&Minute> = self.done(symbol, t as i64).filter(|m| m.regular).collect();
        let before = self.prev.get(symbol);
        Event::Snapshot(Snapshot {
            symbol: symbol.to_owned(),
            price: self.price(symbol, t).map(cents),
            previous_close: before.map(|(close, _)| *close),
            open: regular.first().map(|m| m.o),
            high: regular.iter().map(|m| m.h).reduce(f64::max),
            low: regular.iter().map(|m| m.l).reduce(f64::min),
            volume: Some(regular.iter().map(|m| m.v).sum()),
            previous_volume: before.map(|(_, volume)| *volume),
            bid: None,
            ask: None,
            time: Some(t as i64),
        })
    }

    fn movers(&self, t: f64) -> Event {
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
        let changes = |v: Vec<(&String, f64, f64)>| -> Vec<Mover> {
            v.into_iter()
                .take(20)
                .map(|(symbol, change, price)| Mover {
                    symbol: symbol.clone(),
                    change: Some(change),
                    price: Some(price),
                })
                .collect()
        };
        let volume = volume.into_iter().take(20);
        Event::Movers {
            day: changes(day),
            m15: changes(m15),
            volume: volume
                .map(|(symbol, volume)| Active { symbol: symbol.clone(), volume, trades: None })
                .collect(),
        }
    }
}

/// Paper trading on the demo: a strategy's decision on the days before the played one, sent
/// through the real order path against [`DemoBroker`]. Its state lives in a session folder
/// that starts empty with each played day.
struct Trading {
    rt: tokio::runtime::Runtime,
    path: norsty_alpaca::orders::OrderPath<crate::demo::broker::DemoBroker>,
    due: crate::api::paper::Due,
    data: std::path::PathBuf,
}

impl Trading {
    const CASH: f64 = 100_000.0;
    const STRATEGY: &str = "momentum";
    const GROUP: usize = 40;
    /// The strategy's own sum, beside the positions carried into the day.
    const CAPITAL: f64 = 40_000.0;

    /// What each position carried into the day has made or lost at the opening price:
    /// two in loss, the rest in profit.
    const CARRIED: [f64; 6] = [1234.0, -349.0, 862.0, 2105.0, -518.0, 417.0];
    /// About what one carried position is worth.
    const CARRIED_SIZE: f64 = 12_000.0;

    /// The positions the account holds from before the played day, on the first stocks
    /// that have a price at the day's start.
    fn carried(day: &Day) -> Vec<crate::demo::broker::Carried> {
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
                crate::demo::broker::Carried {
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

    fn start(data: &Path, day: &Day) -> anyhow::Result<Self> {
        let session = crate::api::paths::demo_session(data);
        if session.exists() {
            std::fs::remove_dir_all(&session)?;
        }
        std::fs::create_dir_all(&session)?;
        let played = norsty_market::time::ny_date(day.from);
        let path = norsty_alpaca::orders::OrderPath::new(
            crate::api::paper::demo_account(data),
            crate::demo::broker::DemoBroker::with_carried(
                Self::CASH,
                &Self::carried(day),
                // Bought at noon of the exchange day before.
                norsty_market::time::ny_at(norsty_data::demo::day_before(played), 12, 0),
            ),
        )?;
        let api = crate::agents::study::api_over(data);
        let market = api.paper_market(Self::GROUP, played)?;
        let due = crate::api::paper::due(Self::STRATEGY, &market)?
            .context("the strategy decided nothing on the demo")?;
        Ok(Self {
            rt: tokio::runtime::Builder::new_current_thread().enable_all().build()?,
            path,
            due,
            data: data.to_path_buf(),
        })
    }

    /// One look of the trading agent at the played moment `t`.
    fn look(&self, day: &Day, t: f64) -> anyhow::Result<()> {
        self.follow_halt().context("the halt")?;
        let broker = self.path.broker();
        broker.tick(t as i64 * 1000, &Self::prices(day, t));
        self.rt.block_on(async {
            crate::api::paper::Session::open(&self.path)?
                .look(&self.due, Self::CAPITAL, broker.day_pnl())
                .await
        })?;
        Ok(())
    }

    fn prices(day: &Day, t: f64) -> std::collections::BTreeMap<String, f64> {
        day.minutes.keys().filter_map(|s| Some((s.clone(), cents(day.price(s, t)?)))).collect()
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
    fn report(&self, day: &Day, t: f64, events: &Events) {
        self.path.broker().tick((t as i64) * 1000, &Self::prices(day, t));
        let (account, positions, orders) = self.path.broker().report();
        events.send(&Event::Account(account));
        events.send(&Event::Positions { list: positions });
        events.send(&Event::Orders { list: orders });
    }
}

/// Plays the demo session until the sender of `rx` is gone.
pub fn run(data: &Path, commands: &Receiver<Command>, events: &Events) -> anyhow::Result<()> {
    let day = Day::load(data)?;
    // Without a decision the market plays with no trading.
    let start_trading = || match Trading::start(data, &day) {
        Ok(t) => Some(t),
        Err(e) => {
            events.error("demo trading", &e);
            None
        }
    };
    let mut trading = start_trading();
    let mut looked = 0i64;
    let mut reported = Instant::now() - Duration::from_secs(3);
    events.send(&Event::Stream {
        state: "live".to_owned(),
        detail: "demo: a synthetic session".to_owned(),
        demo: true,
    });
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
            events.send(&Event::Session { from: day.from });
            sent_to = day.from;
            drop(trading.take());
            trading = start_trading();
            looked = 0;
            for s in &on {
                day.done(s, t as i64).for_each(|m| events.send(&m.bar(s)));
            }
        }
        last_t = t;
        let minute = (t as i64) / 60 * 60;
        if minute > sent_to {
            for s in &on {
                day.done(s, minute).filter(|m| m.t >= sent_to).for_each(|m| events.send(&m.bar(s)));
            }
            sent_to = minute;
        }
        if last_trade.elapsed() >= Duration::from_millis(1000) {
            last_trade = Instant::now();
            for s in &on {
                if let (Some(m), Some(p)) = (day.current(s, t as i64), day.price(s, t)) {
                    events.send(&Event::Trade {
                        symbol: s.clone(),
                        price: cents(p),
                        size: (m.v / 60.0).round(),
                        time: t,
                    });
                }
            }
        }
        loop {
            match commands.try_recv() {
                Ok(Command::Realtime(symbols)) => {
                    let want: BTreeSet<String> = tickers(&symbols)
                        .into_iter()
                        .filter(|s| day.minutes.contains_key(s))
                        .take(MAX_REALTIME)
                        .collect();
                    for s in want.difference(&on) {
                        day.done(s, minute).for_each(|m| events.send(&m.bar(s)));
                    }
                    on = want;
                    events.send(&Event::Realtime { symbols: on.iter().cloned().collect() });
                }
                Ok(Command::Snapshots(symbols)) => tickers(&symbols)
                    .iter()
                    .filter(|s| day.minutes.contains_key(*s))
                    .for_each(|s| events.send(&day.snapshot(s, t))),
                Ok(Command::Movers) => events.send(&day.movers(t)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        // The trading agent's look comes after the Terminal's commands: the stream
        // must not wait for it.
        if let Some(tr) = &trading {
            // The trading agent looks once a played minute.
            if minute > looked {
                looked = minute;
                if let Err(e) = tr.look(&day, t) {
                    events.error("demo trading", &format!("{e:#}"));
                }
            }
            if reported.elapsed() >= Duration::from_secs(3) {
                reported = Instant::now();
                tr.report(&day, t, events);
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
