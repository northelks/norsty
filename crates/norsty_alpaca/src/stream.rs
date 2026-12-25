//! Alpaca's market data stream: one WebSocket per feed, the auth message, subscribe and
//! unsubscribe on the same connection, trades and finished minute bars as [`Event`]s, and a
//! reconnect two seconds after a drop. Alpaca allows few connections: a host opens one.

use std::collections::BTreeSet;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

/// One event of the stream.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// `time` is in epoch seconds with a fraction.
    Trade {
        symbol: String,
        price: f64,
        size: f64,
        time: f64,
    },
    /// A finished one-minute bar: open, high, low, close, volume.
    Bar {
        symbol: String,
        time: i64,
        ohlcv: [f64; 5],
    },
    State(State),
}

/// The connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Connected and subscribed: anything missed since the last time is a gap to fill.
    Live,
    /// The connection dropped, with why; the stream comes back by itself.
    Reconnecting(String),
    /// Alpaca refused something.
    Error(String),
}

/// How long to wait before connecting again after a drop.
const AGAIN: Duration = Duration::from_secs(2);
/// The same after Alpaca refused a limit (405, 406): a connection of a feed that just quit can
/// still count for a few seconds.
const AGAIN_OVER_LIMIT: Duration = Duration::from_secs(12);
const CONNECT: Duration = Duration::from_secs(10);

/// No quotes: nothing reads them, and each channel counts against the plan's symbol limit
/// (the free plan answered 405 "symbol limit exceeded" with three channels of 30).
fn channels(action: &str, symbols: &[String]) -> String {
    json!({ "action": action, "trades": symbols, "bars": symbols }).to_string()
}

/// One message of the stream as an event; `None` for the kinds nothing here reads.
fn event(m: &Value) -> Option<Event> {
    let symbol = m["S"].as_str()?.to_owned();
    let time = m["t"].as_str()?.parse::<jiff::Timestamp>().ok()?;
    let number = |name: &str| m[name].as_f64();
    match m["T"].as_str()? {
        "t" => Some(Event::Trade {
            symbol,
            price: number("p")?,
            size: number("s")?,
            time: time.as_millisecond() as f64 / 1000.0,
        }),
        "b" => Some(Event::Bar {
            symbol,
            time: time.as_second(),
            ohlcv: [number("o")?, number("h")?, number("l")?, number("c")?, number("v")?],
        }),
        _ => None,
    }
}

/// What the running connection and its handle share.
#[derive(Debug, Default)]
struct Shared {
    symbols: BTreeSet<String>,
    /// The open connection's outbox, there from the moment Alpaca let us in: a subscribe
    /// sent before that is refused.
    outbox: Option<mpsc::UnboundedSender<String>>,
}

impl Shared {
    fn say(&self, message: String) {
        if let Some(outbox) = &self.outbox
            && outbox.send(message).is_err()
        {
            // The connection just dropped: the next one subscribes to the whole set.
            tracing::debug!("stream: the connection is gone");
        }
    }
}

/// A running stream; dropping it closes the connection.
#[derive(Debug)]
pub struct Stream {
    shared: Arc<Mutex<Shared>>,
    _stop: watch::Sender<()>,
}

impl Stream {
    /// Connects to `url` (`wss://stream.data.alpaca.markets/v2/<feed>`) on the runtime this
    /// is called in and sends what comes to `sink`; the symbols come with [`Self::set`].
    pub fn open(
        url: &str,
        key: &str,
        secret: &str,
        sink: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        crate::tls();
        let shared = Arc::<Mutex<Shared>>::default();
        let (stop, mut stopped) = watch::channel(());
        let auth = json!({ "action": "auth", "key": key, "secret": secret }).to_string();
        let (url, mine) = (url.to_owned(), Arc::clone(&shared));
        tokio::spawn(async move {
            let work = async {
                loop {
                    let (why, wait) = connection(&url, &auth, &mine, &sink).await;
                    mine.lock().outbox = None;
                    sink(Event::State(State::Reconnecting(why)));
                    tokio::time::sleep(wait).await;
                }
            };
            tokio::select! {
                // Only the handle's end changes it.
                _ = stopped.changed() => {}
                () = work => {}
            }
        });
        Self { shared, _stop: stop }
    }

    /// The symbols to stream from now on: the whole set, not a change.
    pub fn set(&self, symbols: &BTreeSet<String>) {
        let mut shared = self.shared.lock();
        let gone: Vec<String> = shared.symbols.difference(symbols).cloned().collect();
        let new: Vec<String> = symbols.difference(&shared.symbols).cloned().collect();
        // First out, then in: the plan limits the symbols at one time.
        if !gone.is_empty() {
            shared.say(channels("unsubscribe", &gone));
        }
        if !new.is_empty() {
            shared.say(channels("subscribe", &new));
        }
        shared.symbols.clone_from(symbols);
    }
}

/// One connection until it drops: why it did, and how long to wait before the next.
async fn connection(
    url: &str,
    auth: &str,
    shared: &Mutex<Shared>,
    sink: &(impl Fn(Event) + Send + Sync),
) -> (String, Duration) {
    let socket = match tokio::time::timeout(CONNECT, tokio_tungstenite::connect_async(url)).await {
        Ok(Ok((socket, _))) => socket,
        Ok(Err(e)) => return (e.to_string().chars().take(80).collect(), AGAIN),
        Err(_) => return ("no answer".to_owned(), AGAIN),
    };
    let (mut write, mut read) = socket.split();
    let (outbox, mut queue) = mpsc::unbounded_channel::<String>();
    if let Err(e) = write.send(Message::Text(auth.into())).await {
        return (e.to_string(), AGAIN);
    }
    loop {
        tokio::select! {
            // Never `None`: this function holds a sender.
            Some(message) = queue.recv() => {
                if let Err(e) = write.send(Message::Text(message.into())).await {
                    return (e.to_string(), AGAIN);
                }
            }
            message = read.next() => {
                let bytes = match message {
                    Some(Ok(Message::Text(text))) => text.as_bytes().to_vec(),
                    Some(Ok(Message::Binary(bytes))) => bytes.to_vec(),
                    Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => continue,
                    Some(Ok(Message::Close(_))) | None => {
                        return ("connection closed".to_owned(), AGAIN);
                    }
                    Some(Err(e)) => return (e.to_string(), AGAIN),
                };
                let Ok(Value::Array(list)) = serde_json::from_slice(&bytes) else { continue };
                for m in &list {
                    if let ControlFlow::Break(why) = heard(m, &outbox, shared, sink) {
                        return (why, AGAIN_OVER_LIMIT);
                    }
                }
            }
        }
    }
}

/// Takes one message; breaks when Alpaca refused a limit and the connection is of no use.
fn heard(
    m: &Value,
    outbox: &mpsc::UnboundedSender<String>,
    shared: &Mutex<Shared>,
    sink: &impl Fn(Event),
) -> ControlFlow<String> {
    match m["T"].as_str() {
        Some("success") if m["msg"] == "authenticated" => {
            let mut shared = shared.lock();
            shared.outbox = Some(outbox.clone());
            let all: Vec<String> = shared.symbols.iter().cloned().collect();
            // An empty subscription is a syntax error at Alpaca.
            if !all.is_empty() {
                shared.say(channels("subscribe", &all));
            }
            drop(shared);
            sink(Event::State(State::Live));
        }
        Some("error") => {
            let why = format!("{}: {}", m["code"], m["msg"].as_str().unwrap_or("refused"));
            sink(Event::State(State::Error(why.clone())));
            if matches!(m["code"].as_i64(), Some(405 | 406)) {
                return ControlFlow::Break(why);
            }
        }
        Some(_) | None => {
            if let Some(event) = event(m) {
                sink(event);
            }
        }
    }
    ControlFlow::Continue(())
}
