//! Alpaca's market data stream: one WebSocket per feed, the auth message, subscribe and
//! unsubscribe on the same connection, trades, quotes and finished minute bars as
//! [`StreamEvent`]s, and a reconnect two seconds after a drop. The host (the feed inside `norsty serve`) keeps
//! the fan-out.

use std::collections::BTreeSet;
use std::sync::Arc;

use futures::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

/// One event of a live market stream. A strategy evaluates finished bars only.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    Trade {
        symbol: String,
        price: f64,
        size: f64,
        t: f64,
    },
    Quote {
        symbol: String,
        bid: f64,
        ask: f64,
        bid_size: f64,
        ask_size: f64,
        t: f64,
    },
    /// A finished one-minute bar: open, high, low, close, volume; trades and VWAP.
    Bar {
        symbol: String,
        t: i64,
        ohlcv: [f64; 5],
        trades: f64,
        vwap: f64,
    },
    /// `live` (connected and subscribed: anything missed since is a gap to backfill),
    /// `reconnecting` (the connection dropped) or `error`.
    Status {
        state: String,
        detail: String,
    },
}

/// A running subscription: symbols come and go on the same connection; dropping it closes
/// the connection.
pub trait StreamControl: Send + Sync {
    fn add(&self, symbols: &[String]);
    fn remove(&self, symbols: &[String]);
}

/// Live trades, quotes and bars. Alpaca allows few connections, so a host keeps one
/// subscription per feed and fans it out; the stream reconnects on its own and reports it
/// with [`StreamEvent::Status`].
pub trait MarketStream: Send + Sync {
    fn name(&self) -> &str;
    /// Starts sending events of `symbols` to `sink` (needs a tokio runtime).
    fn subscribe(
        &self,
        symbols: &[String],
        sink: Box<dyn Fn(StreamEvent) + Send + Sync>,
    ) -> Result<Box<dyn StreamControl>, String>;
}

/// The stream of one feed (`wss://stream.data.alpaca.markets/v2/<feed>`).
#[derive(Clone)]
pub struct AlpacaStream {
    url: String,
    key: String,
    secret: String,
}

impl std::fmt::Debug for AlpacaStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AlpacaStream").field("url", &self.url).finish_non_exhaustive()
    }
}

impl AlpacaStream {
    pub fn new(url: &str, key: &str, secret: &str) -> Self {
        Self { url: url.to_string(), key: key.to_string(), secret: secret.to_string() }
    }
}

/// How long to wait before connecting again after Alpaca refused a limit (405, 406).
#[cfg(not(test))]
const LIMIT_BACKOFF: std::time::Duration = std::time::Duration::from_secs(10);
#[cfg(test)]
const LIMIT_BACKOFF: std::time::Duration = std::time::Duration::from_millis(500);

fn channels(action: &str, symbols: &[String]) -> String {
    // No quotes: nothing reads them, and each channel counts against the plan's symbol limit
    // (the free plan answered 405 "symbol limit exceeded" with three channels of 30).
    json!({"action": action, "trades": symbols, "bars": symbols}).to_string()
}

/// RFC 3339 with nanoseconds -> epoch seconds.
pub fn epoch(ts: &str) -> f64 {
    let ts = ts.trim_end_matches('Z');
    let (head, frac) = ts.split_once('.').unwrap_or((ts, ""));
    let base = format!("{head}Z").parse::<jiff::Timestamp>().map_or(0.0, |t| t.as_second() as f64);
    base + if !frac.is_empty() && frac.chars().all(|c| c.is_ascii_digit()) {
        format!("0.{frac}").parse::<f64>().unwrap_or(0.0)
    } else {
        0.0
    }
}

/// One message of the stream as an event.
pub fn event(m: &Value) -> Option<StreamEvent> {
    let s = m["S"].as_str()?.to_string();
    let t = epoch(m["t"].as_str().unwrap_or(""));
    let f = |k: &str| m[k].as_f64().unwrap_or(0.0);
    Some(match m["T"].as_str()? {
        "t" => StreamEvent::Trade { symbol: s, price: f("p"), size: f("s"), t },
        "q" => StreamEvent::Quote {
            symbol: s,
            bid: f("bp"),
            ask: f("ap"),
            bid_size: f("bs"),
            ask_size: f("as"),
            t,
        },
        "b" => StreamEvent::Bar {
            symbol: s,
            t: t as i64,
            ohlcv: [f("o"), f("h"), f("l"), f("c"), f("v")],
            trades: f("n"),
            vwap: f("vw"),
        },
        _ => return None,
    })
}

struct Control {
    symbols: Arc<Mutex<BTreeSet<String>>>,
    /// The open connection's outbox (subscribe and unsubscribe messages).
    tx: Arc<Mutex<Option<mpsc::UnboundedSender<String>>>>,
    stop: watch::Sender<bool>,
}

impl StreamControl for Control {
    fn add(&self, symbols: &[String]) {
        let new: Vec<String> = {
            let mut g = self.symbols.lock();
            symbols.iter().filter(|s| g.insert((*s).clone())).cloned().collect()
        };
        if let (false, Some(tx)) = (new.is_empty(), self.tx.lock().as_ref()) {
            let _ = tx.send(channels("subscribe", &new));
        }
    }

    fn remove(&self, symbols: &[String]) {
        let gone: Vec<String> = {
            let mut g = self.symbols.lock();
            symbols.iter().filter(|s| g.remove(*s)).cloned().collect()
        };
        if let (false, Some(tx)) = (gone.is_empty(), self.tx.lock().as_ref()) {
            let _ = tx.send(channels("unsubscribe", &gone));
        }
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}

impl MarketStream for AlpacaStream {
    fn name(&self) -> &str {
        "alpaca"
    }

    fn subscribe(
        &self,
        symbols: &[String],
        sink: Box<dyn Fn(StreamEvent) + Send + Sync>,
    ) -> Result<Box<dyn StreamControl>, String> {
        let rt = tokio::runtime::Handle::try_current().map_err(|e| e.to_string())?;
        norsty_core::tls();
        let set = Arc::new(Mutex::new(symbols.iter().cloned().collect::<BTreeSet<_>>()));
        let outbox: Arc<Mutex<Option<mpsc::UnboundedSender<String>>>> = Arc::default();
        let (stop, mut stopped) = watch::channel(false);
        let (me, set2, outbox2) = (self.clone(), set.clone(), outbox.clone());
        let status = |sink: &dyn Fn(StreamEvent), state: &str, detail: &str| {
            sink(StreamEvent::Status { state: state.into(), detail: detail.into() });
        };
        rt.spawn(async move {
            loop {
                if *stopped.borrow() {
                    return;
                }
                let conn = tokio::time::timeout(
                    std::time::Duration::from_secs(10),
                    tokio_tungstenite::connect_async(me.url.as_str()),
                )
                .await;
                match conn {
                    Ok(Ok((ws, _))) => {
                        let (mut w, mut r) = ws.split();
                        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
                        // The outbox opens only after the auth succeeds: a subscribe sent
                        // before it is refused, and the authenticated branch sends the
                        // whole set anyway.
                        let mut limited = false;
                        let _ = tx.send(json!({"action": "auth", "key": me.key, "secret": me.secret}).to_string());
                        let writer = tokio::spawn(async move {
                            while let Some(m) = rx.recv().await {
                                if w.send(tokio_tungstenite::tungstenite::Message::Text(m.into())).await.is_err() {
                                    break;
                                }
                            }
                        });
                        loop {
                            tokio::select! {
                                _ = stopped.changed() => { writer.abort(); *outbox2.lock() = None; return; }
                                msg = r.next() => {
                                    let Some(Ok(msg)) = msg else { break };
                                    let text = match msg {
                                        tokio_tungstenite::tungstenite::Message::Text(t) => t.to_string(),
                                        tokio_tungstenite::tungstenite::Message::Binary(b) => String::from_utf8_lossy(&b).into_owned(),
                                        tokio_tungstenite::tungstenite::Message::Close(_) => break,
                                        tokio_tungstenite::tungstenite::Message::Ping(_)
                                        | tokio_tungstenite::tungstenite::Message::Pong(_)
                                        | tokio_tungstenite::tungstenite::Message::Frame(_) => continue,
                                    };
                                    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&text) else { continue };
                                    for m in list {
                                        match m["T"].as_str() {
                                            Some("success") if m["msg"] == "authenticated" => {
                                                let all: Vec<String> = set2.lock().iter().cloned().collect();
                                                // An empty subscription is a syntax error at Alpaca.
                                                if !all.is_empty() {
                                                    let _ = tx.send(channels("subscribe", &all));
                                                }
                                                *outbox2.lock() = Some(tx.clone());
                                                status(&*sink, "live", "");
                                            }
                                            Some("error") => {
                                                // 405 symbol limit, 406 connection limit: a
                                                // connection of a feed that just quit can still
                                                // count at Alpaca for a few seconds.
                                                limited |= matches!(m["code"].as_i64(), Some(405 | 406));
                                                status(&*sink, "error", &format!("{}: {}", m["code"], m["msg"].as_str().unwrap_or("")));
                                            }
                                            _ => if let Some(ev) = event(&m) { sink(ev) },
                                        }
                                    }
                                    // Over a limit: drop this connection and try again later.
                                    if limited { break; }
                                }
                            }
                        }
                        writer.abort();
                        *outbox2.lock() = None;
                        status(&*sink, "reconnecting", "connection closed");
                        if limited {
                            tokio::select! {
                                _ = stopped.changed() => return,
                                () = tokio::time::sleep(LIMIT_BACKOFF) => {}
                            }
                        }
                    }
                    Ok(Err(e)) => status(&*sink, "reconnecting", &e.to_string().chars().take(80).collect::<String>()),
                    Err(_) => status(&*sink, "reconnecting", "TimeoutError"),
                }
                tokio::select! {
                    _ = stopped.changed() => return,
                    () = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
                }
            }
        });
        Ok(Box::new(Control { symbols: set, tx: outbox, stop }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_become_events() {
        let t = event(
            &json!({"T": "t", "S": "AAPL", "p": 10.5, "s": 3, "t": "2025-01-02T14:30:00.25Z"}),
        )
        .unwrap();
        assert_eq!(
            t,
            StreamEvent::Trade {
                symbol: "AAPL".into(),
                price: 10.5,
                size: 3.0,
                t: 1_735_828_200.25
            }
        );
        let b = event(&json!({"T": "b", "S": "AAPL", "o": 1, "h": 2, "l": 0.5, "c": 1.5, "v": 100, "n": 7, "vw": 1.2, "t": "2025-01-02T14:30:00Z"})).unwrap();
        assert!(matches!(b, StreamEvent::Bar { t: 1_735_828_200, trades, .. } if trades == 7.0));
        assert!(event(&json!({"T": "x", "S": "A"})).is_none());
    }

    /// Against a local server speaking Alpaca's protocol: auth, the subscription with a
    /// symbol added on the open connection, a trade and a bar, then a drop and a reconnect.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn subscribes_streams_and_reconnects() {
        use tokio_tungstenite::tungstenite::Message;
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let seen2 = seen.clone();
        tokio::spawn(async move {
            for round in 0..2 {
                let (sock, _) = l.accept().await.unwrap();
                let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
                let auth = ws.next().await.unwrap().unwrap().into_text().unwrap().to_string();
                assert!(auth.contains("\"auth\""));
                ws.send(Message::Text(r#"[{"T":"success","msg":"authenticated"}]"#.into()))
                    .await
                    .unwrap();
                for _ in 0..if round == 0 { 2 } else { 1 } {
                    let m = ws.next().await.unwrap().unwrap().into_text().unwrap().to_string();
                    seen2.lock().push(m);
                }
                ws.send(Message::Text(r#"[{"T":"t","S":"AAPL","p":10.0,"s":1,"t":"2025-01-02T14:30:00Z"},{"T":"b","S":"AAPL","o":1,"h":2,"l":1,"c":2,"v":5,"t":"2025-01-02T14:30:00Z"}]"#.into())).await.unwrap();
                if round == 1 {
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
            }
        });
        let events: Arc<Mutex<Vec<StreamEvent>>> = Arc::default();
        let ev2 = events.clone();
        let s = AlpacaStream::new(&format!("ws://{addr}"), "k", "s");
        let ctl = s.subscribe(&["AAPL".into()], Box::new(move |e| ev2.lock().push(e))).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        ctl.add(&["MSFT".into()]);
        tokio::time::sleep(std::time::Duration::from_millis(3_500)).await;
        let ev = events.lock().clone();
        let lives = ev
            .iter()
            .filter(|e| matches!(e, StreamEvent::Status { state, .. } if state == "live"))
            .count();
        assert_eq!(lives, 2, "{ev:?}");
        assert!(
            ev.iter()
                .any(|e| matches!(e, StreamEvent::Status { state, .. } if state == "reconnecting"))
        );
        assert!(
            ev.iter().any(|e| matches!(e, StreamEvent::Bar { symbol, .. } if symbol == "AAPL"))
        );
        let s = seen.lock().clone();
        assert!(s[0].contains("subscribe") && s[0].contains("AAPL"), "{s:?}");
        assert!(s[1].contains("MSFT"), "{s:?}");
        assert!(
            s[2].contains("AAPL") && s[2].contains("MSFT"),
            "the reconnect subscribes to both: {s:?}"
        );
        drop(ctl);
    }

    /// Regression (2026-12-08): a symbol added before the auth answer is not sent before
    /// it, and a 405 drops the connection and subscribes again after a pause.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn waits_for_auth_and_retries_after_a_limit() {
        use tokio_tungstenite::tungstenite::Message;
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let seen2 = seen.clone();
        tokio::spawn(async move {
            for round in 0..2 {
                let (sock, _) = l.accept().await.unwrap();
                let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
                let auth = ws.next().await.unwrap().unwrap().into_text().unwrap().to_string();
                assert!(auth.contains("\"auth\""));
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                ws.send(Message::Text(r#"[{"T":"success","msg":"authenticated"}]"#.into()))
                    .await
                    .unwrap();
                let m = ws.next().await.unwrap().unwrap().into_text().unwrap().to_string();
                seen2.lock().push(m);
                if round == 0 {
                    ws.send(Message::Text(
                        r#"[{"T":"error","code":405,"msg":"symbol limit exceeded"}]"#.into(),
                    ))
                    .await
                    .unwrap();
                    // The client closes; read until it does.
                    while let Some(Ok(_)) = ws.next().await {}
                } else {
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
            }
        });
        let events: Arc<Mutex<Vec<StreamEvent>>> = Arc::default();
        let ev2 = events.clone();
        let s = AlpacaStream::new(&format!("ws://{addr}"), "k", "s");
        let ctl = s.subscribe(&["AAPL".into()], Box::new(move |e| ev2.lock().push(e))).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        ctl.add(&["MSFT".into()]);
        // 0.4 s auth, the pause after a limit and the usual 2 s before a reconnect.
        tokio::time::sleep(std::time::Duration::from_millis(4_000)).await;
        let s = seen.lock().clone();
        assert_eq!(s.len(), 2, "{s:?}");
        for m in &s {
            assert!(m.contains("subscribe") && m.contains("AAPL") && m.contains("MSFT"), "{s:?}");
        }
        let ev = events.lock().clone();
        assert!(
            ev.iter().any(|e| matches!(e, StreamEvent::Status { state, detail } if state == "error" && detail.starts_with("405"))),
            "{ev:?}"
        );
        drop(ctl);
    }
}
