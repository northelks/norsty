//! The live link to Alpaca inside `norsty serve`: the stream of at most 30 symbols (the free
//! plan's limit), snapshots and movers on demand, and every three seconds the paper account
//! with its positions and orders. Read only: the feed never sends an order. It ends when its
//! commands' sender goes.

use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use norsty_alpaca::stream::{Event as Streamed, State, Stream};
use norsty_alpaca::{Access, BrokerError, Live};
use norsty_proto::feed::{Active, Event, Mover, Snapshot};
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::serve::feed::{Command, Events};

/// The most symbols on the stream.
pub const MAX_REALTIME: usize = 30;
/// Alpaca's most symbols in one question.
const SNAPSHOTS_AT_ONCE: usize = 100;
/// The least seconds between two trades of a symbol sent on: a chart needs no more.
const TRADE_EVERY: f64 = 0.25;
const ACCOUNT_EVERY: Duration = Duration::from_secs(3);

/// The symbols of a command as tickers, each once.
pub fn tickers(symbols: &[String]) -> BTreeSet<String> {
    symbols.iter().filter_map(|s| norsty_market::ticker(s)).collect()
}

fn snapshot(symbol: &str, s: &Value) -> Snapshot {
    let (day, before) = (&s["dailyBar"], &s["prevDailyBar"]);
    let time = s["latestTrade"]["t"].as_str().and_then(|t| t.parse::<jiff::Timestamp>().ok());
    Snapshot {
        symbol: symbol.to_owned(),
        price: s["latestTrade"]["p"].as_f64().or_else(|| day["c"].as_f64()),
        previous_close: before["c"].as_f64(),
        open: day["o"].as_f64(),
        high: day["h"].as_f64(),
        low: day["l"].as_f64(),
        volume: day["v"].as_f64(),
        previous_volume: before["v"].as_f64(),
        bid: s["latestQuote"]["bp"].as_f64(),
        ask: s["latestQuote"]["ap"].as_f64(),
        time: time.map(jiff::Timestamp::as_second),
    }
}

async fn snapshots(live: &Live, events: &Events, symbols: &[String]) {
    for chunk in symbols.chunks(SNAPSHOTS_AT_ONCE) {
        match live.snapshots(chunk).await {
            Ok(answer) => {
                for (symbol, s) in answer.as_object().into_iter().flatten() {
                    events.send(&Event::Snapshot(snapshot(symbol, s)));
                }
            }
            Err(e) => events.error("snapshots", &e),
        }
    }
}

fn rows(answer: &Value) -> impl Iterator<Item = &Value> {
    answer.as_array().into_iter().flatten()
}

/// The day's gainers and most traded (Alpaca's screener), and the gainers of the last 15
/// minutes among those, from their minute bars.
async fn movers(live: &Live) -> Result<Event, BrokerError> {
    let (gainers, traded) = (live.movers().await?, live.most_traded().await?);
    let day: Vec<Mover> = rows(&gainers["gainers"])
        .filter_map(|g| {
            Some(Mover {
                symbol: g["symbol"].as_str()?.to_owned(),
                change: g["percent_change"].as_f64().map(|p| p / 100.0),
                price: g["price"].as_f64(),
            })
        })
        .collect();
    let volume: Vec<Active> = rows(&traded["most_actives"])
        .filter_map(|g| {
            Some(Active {
                symbol: g["symbol"].as_str()?.to_owned(),
                volume: g["volume"].as_f64()?,
                trades: g["trade_count"].as_f64(),
            })
        })
        .collect();
    let pool: BTreeSet<&String> =
        day.iter().map(|g| &g.symbol).chain(volume.iter().map(|g| &g.symbol)).collect();
    let pool: Vec<String> = pool.into_iter().cloned().collect();
    let m15 = if pool.is_empty() { Vec::new() } else { last_15_minutes(live, &pool).await? };
    Ok(Event::Movers { day, m15, volume })
}

async fn last_15_minutes(live: &Live, pool: &[String]) -> Result<Vec<Mover>, BrokerError> {
    let start = jiff::Timestamp::now() - jiff::SignedDuration::from_mins(20);
    let bars = live.minutes(pool, &start.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()).await?;
    let mut gainers: Vec<(f64, Mover)> = Vec::new();
    for (symbol, bars) in bars["bars"].as_object().into_iter().flatten() {
        let closes: Vec<f64> = rows(bars).filter_map(|x| x["c"].as_f64()).collect();
        let [.., _, last] = closes[..] else { continue };
        let first = closes[closes.len().saturating_sub(16)];
        if first > 0.0 {
            let change = last / first - 1.0;
            let symbol = symbol.clone();
            gainers.push((change, Mover { symbol, change: Some(change), price: Some(last) }));
        }
    }
    gainers.sort_by(|a, b| b.0.total_cmp(&a.0));
    gainers.truncate(MAX_REALTIME);
    Ok(gainers.into_iter().map(|(_, mover)| mover).collect())
}

fn read<T: DeserializeOwned>(answer: Value) -> Result<T, BrokerError> {
    serde_json::from_value(answer).map_err(|e| BrokerError::Shape(e.to_string()))
}

async fn account(live: &Live, events: &Events) -> Result<(), BrokerError> {
    events.send(&Event::Account(read(live.account().await?)?));
    events.send(&Event::Positions { list: read(live.positions().await?)? });
    events.send(&Event::Orders { list: read(live.orders().await?)? });
    Ok(())
}

/// Sends the stream on, a symbol's trades thinned out.
fn forward(events: Events) -> impl Fn(Streamed) + Send + Sync {
    let last: Mutex<HashMap<String, f64>> = Mutex::default();
    move |streamed| match streamed {
        Streamed::Trade { symbol, price, size, time } => {
            {
                let mut last = last.lock();
                let before = last.entry(symbol.clone()).or_insert(0.0);
                if time - *before < TRADE_EVERY {
                    return;
                }
                *before = time;
            }
            events.send(&Event::Trade { symbol, price, size, time });
        }
        Streamed::Bar { symbol, time, ohlcv: [open, high, low, close, volume] } => {
            events.send(&Event::Bar { symbol, time, open, high, low, close, volume });
        }
        Streamed::State(state) => {
            let (state, detail) = match state {
                State::Live => ("live", String::new()),
                State::Reconnecting(why) => ("reconnecting", why),
                State::Error(why) => ("error", why),
            };
            events.send(&Event::Stream { state: state.to_owned(), detail, demo: false });
        }
    }
}

/// The feed on commands from `commands`, until their sender is gone.
pub fn run(commands: Receiver<Command>, events: &Events) -> anyhow::Result<()> {
    let s = crate::api::config::Settings::load();
    // A demo store plays its own synthetic session: live bars of real symbols would mix
    // into its charts.
    if norsty_data::demo::is_demo(&s.data) {
        return crate::demo::feed::run(&s.data, &commands, events);
    }
    let Some((key, secret)) = s.alpaca_keys() else {
        let detail = "no Alpaca keys: Settings → Alpaca".to_owned();
        events.send(&Event::Stream { state: "off".to_owned(), detail, demo: false });
        return Ok(());
    };
    let access = Access {
        key: &key,
        secret: &secret,
        data_url: &s.alpaca_data_url,
        trading_url: &s.alpaca_paper_url,
        per_minute: s.data_rpm,
    };
    let live = Live::new(&access, &s.feed)?;
    let url = format!("{}/{}", s.stream_url.trim_end_matches('/'), s.feed);
    // The commands into the runtime; when their sender goes, so does this one.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || commands.into_iter().try_for_each(|command| tx.send(command)));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    rt.block_on(async move {
        let stream = Stream::open(&url, &key, &secret, forward(events.clone()));
        let mut tick = tokio::time::interval(ACCOUNT_EVERY);
        loop {
            // Each question on its own task: a slow answer must not hold the next command.
            let (live, events) = (live.clone(), events.clone());
            tokio::select! {
                _ = tick.tick() => {
                    tokio::spawn(async move {
                        if let Err(e) = account(&live, &events).await {
                            events.error("account", &e);
                        }
                    });
                }
                command = rx.recv() => match command {
                    None => return,
                    Some(Command::Realtime(symbols)) => {
                        let symbols = tickers(&symbols).into_iter().take(MAX_REALTIME).collect();
                        stream.set(&symbols);
                        events.send(&Event::Realtime { symbols: symbols.into_iter().collect() });
                    }
                    Some(Command::Snapshots(symbols)) => {
                        let symbols: Vec<String> = tickers(&symbols).into_iter().collect();
                        tokio::spawn(async move { snapshots(&live, &events, &symbols).await });
                    }
                    Some(Command::Movers) => {
                        tokio::spawn(async move {
                            match movers(&live).await {
                                Ok(found) => events.send(&found),
                                Err(e) => events.error("movers", &e),
                            }
                        });
                    }
                },
            }
        }
    });
    Ok(())
}
