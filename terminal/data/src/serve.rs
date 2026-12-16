//! The Terminal's client of `norsty serve` (plan A5): requests by id over the child's stdin,
//! replies matched to their callers, notifications (the feed, progress) kept for the next
//! drain. A client whose server ended fails its pending calls and says it is dead; the app
//! starts a new one on the next call.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use norsty_proto::{Error, ErrorKind};
use serde_json::{Value, json};

type Deliver = Box<dyn FnOnce(Result<Value, Error>) + Send>;
type Pending = Arc<Mutex<HashMap<u64, Deliver>>>;

/// One connection to a `norsty serve`.
pub struct Client {
    writer: Mutex<Box<dyn Write + Send>>,
    pending: Pending,
    notifications: Mutex<Receiver<Value>>,
    next: AtomicU64,
    alive: Arc<AtomicBool>,
    child: Option<Mutex<Child>>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Client").field("alive", &self.alive()).finish_non_exhaustive()
    }
}

fn ended() -> Error {
    Error::new(ErrorKind::Internal, "norsty serve has ended")
}

/// The error of a reply's `error` object: its typed `data`, else its message.
fn error_of(error: &Value) -> Error {
    serde_json::from_value(error["data"].clone()).unwrap_or_else(|_| {
        Error::new(ErrorKind::Internal, error["message"].as_str().unwrap_or("failed"))
    })
}

impl Client {
    /// Starts `command` (a `norsty serve` pointed at its store) as the server.
    pub fn spawn(mut command: Command) -> std::io::Result<Self> {
        let mut child = command
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let missing = || std::io::Error::other("the child has no pipe");
        let stdin = child.stdin.take().ok_or_else(missing)?;
        let stdout = child.stdout.take().ok_or_else(missing)?;
        Ok(Self::over(std::io::BufReader::new(stdout), stdin, Some(child)))
    }

    /// A client over any pipe pair: `reader` gives the server's messages, `writer` takes the
    /// client's.
    pub fn over(
        reader: impl BufRead + Send + 'static,
        writer: impl Write + Send + 'static,
        child: Option<Child>,
    ) -> Self {
        let pending: Pending = Arc::default();
        let alive = Arc::new(AtomicBool::new(true));
        let (notify, notifications) = channel();
        let (reading, live) = (Arc::clone(&pending), Arc::clone(&alive));
        std::thread::spawn(move || {
            read(reader, &reading, &notify);
            live.store(false, Ordering::Relaxed);
            let left: Vec<Deliver> = reading
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .drain()
                .map(|(_, deliver)| deliver)
                .collect();
            for deliver in left {
                deliver(Err(ended()));
            }
        });
        Self {
            writer: Mutex::new(Box::new(writer)),
            pending,
            notifications: Mutex::new(notifications),
            next: AtomicU64::new(1),
            alive,
            child: child.map(Mutex::new),
        }
    }

    /// Whether the server still answers.
    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    /// Calls `method`; `deliver` gets the answer on the reader's thread. Its id, for
    /// [`Client::cancel`].
    pub fn call_with(&self, method: &str, params: Value, deliver: Deliver) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        if !self.alive() {
            deliver(Err(ended()));
            return id;
        }
        self.pending.lock().unwrap_or_else(PoisonError::into_inner).insert(id, deliver);
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        if !self.send(&request) {
            let deliver = self.pending.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
            if let Some(deliver) = deliver {
                deliver(Err(ended()));
            }
        }
        id
    }

    /// Calls `method`; the answer comes on the receiver.
    pub fn call(&self, method: &str, params: Value) -> Receiver<Result<Value, Error>> {
        let (sender, receiver): (Sender<Result<Value, Error>>, _) = channel();
        self.call_with(
            method,
            params,
            Box::new(move |answer| {
                // The asker may have gone; then nobody wants the answer.
                drop(sender.send(answer));
            }),
        );
        receiver
    }

    /// Asks the server to stop call `id` at its next piece (`serve.cancel`).
    pub fn cancel(&self, id: u64) {
        self.send(&json!({ "jsonrpc": "2.0", "method": "serve.cancel", "params": { "id": id } }));
    }

    /// The notifications that came since the last drain, oldest first.
    pub fn drain(&self) -> Vec<Value> {
        self.notifications.lock().unwrap_or_else(PoisonError::into_inner).try_iter().collect()
    }

    fn send(&self, message: &Value) -> bool {
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        writeln!(writer, "{message}").and_then(|()| writer.flush()).is_ok()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Some(child) = &self.child {
            let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
            if let Err(error) = child.kill() {
                eprintln!("serve: {error}");
            }
            if let Err(error) = child.wait() {
                eprintln!("serve: {error}");
            }
        }
    }
}

/// Reads the server's messages until it ends: replies to their callers, the rest kept.
fn read(reader: impl BufRead, pending: &Pending, notify: &Sender<Value>) {
    for line in reader.lines() {
        let Ok(line) = line else { return };
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        let reply = message.get("result").is_some() || message.get("error").is_some();
        match message.get("id").and_then(Value::as_u64) {
            Some(id) if reply => {
                let deliver = pending.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
                if let Some(deliver) = deliver {
                    deliver(match message.get("error") {
                        Some(error) => Err(error_of(error)),
                        None => Ok(message["result"].clone()),
                    });
                }
            }
            Some(_) | None => {
                if message.get("method").is_some() && notify.send(message).is_err() {
                    return;
                }
            }
        }
    }
}

/// The feed's event a notification of `serve` carries; `None` for one that is not the
/// feed's (progress). An event that does not read as its type comes as an error event with
/// its text, so nothing the feed said is lost.
#[must_use]
pub fn feed_event(notification: &Value) -> Option<norsty_proto::feed::Event> {
    let event = feed_line(notification)?;
    Some(serde_json::from_value(event.clone()).unwrap_or_else(|e| {
        norsty_proto::feed::Event::Error {
            what: format!("an event that does not read ({e})"),
            detail: event.to_string(),
        }
    }))
}

/// The feed's event line for a notification (`{"k": …}`).
fn feed_line(notification: &Value) -> Option<Value> {
    let kind = match notification.get("method").and_then(Value::as_str)? {
        "market.trade" => "t",
        "market.bar" => "b",
        "market.snapshot" => "snap",
        "market.movers" => "movers",
        "market.stream" => "stream",
        "market.session" => "session",
        "market.realtime" => "realtime",
        "paper.account" => "account",
        "paper.positions" => "positions",
        "paper.orders" => "orders",
        "log.error" => "error",
        _ => return None,
    };
    let mut event = notification.get("params").cloned().unwrap_or_else(|| json!({}));
    event.as_object_mut()?.insert("k".to_owned(), json!(kind));
    Some(event)
}

/// The `serve` request a feed command (`{"realtime": […]}`, `{"snapshots": […]}`,
/// `{"movers": true}`) asks for.
#[must_use]
pub fn feed_request(command: &Value) -> Option<(&'static str, Value)> {
    if let Some(symbols) = command.get("realtime") {
        Some(("market.realtime", json!({ "symbols": symbols })))
    } else if let Some(symbols) = command.get("snapshots") {
        Some(("market.snapshots", json!({ "symbols": symbols })))
    } else if command.get("movers").is_some() {
        Some(("market.movers", json!({})))
    } else {
        None
    }
}

/// The `serve` request a `norsty data …` command line asks for (the Terminal's calls of
/// `docs/design/api.md` §1), `None` for one `serve` does not answer.
#[must_use]
pub fn request_of(args: &[String]) -> Option<(&'static str, Value)> {
    let mut words: Vec<&str> = Vec::new();
    let mut flags: HashMap<&str, &str> = HashMap::new();
    let mut refresh = false;
    let mut at = 0;
    while at < args.len() {
        let arg = args[at].as_str();
        match arg {
            "--refresh" => refresh = true,
            "--limit" | "--tf" | "--from" | "--to" => {
                flags.insert(arg, args.get(at + 1).map_or("", String::as_str));
                at += 1;
            }
            word => words.push(word),
        }
        at += 1;
    }
    let word = |i: usize| words.get(i).copied();
    let limit = flags.get("--limit").and_then(|l| l.parse::<u64>().ok());
    let mut params = serde_json::Map::new();
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            params.insert(key.to_owned(), value);
        }
    };
    let method = match word(0)? {
        "status" => "data.status",
        "assets" => {
            put("query", Some(json!(word(1).unwrap_or_default())));
            put("limit", limit.map(Value::from));
            "data.assets"
        }
        name @ ("bars" | "news") => {
            put("symbol", Some(json!(word(1)?)));
            put("limit", limit.map(Value::from));
            put("refresh", Some(json!(refresh)));
            if name == "bars" { "data.bars" } else { "data.news" }
        }
        "company" => {
            put("symbol", Some(json!(word(1)?)));
            put("refresh", Some(json!(refresh)));
            "data.company"
        }
        "list" => {
            put("symbol", word(1).map(Value::from));
            "data.list"
        }
        name @ ("get" | "rm") => {
            put("kind", Some(json!(word(1)?)));
            put("symbol", Some(json!(word(2)?)));
            put("timeframe", flags.get("--tf").map(|x| json!(x)));
            put("from", flags.get("--from").map(|x| json!(x)));
            put("to", flags.get("--to").map(|x| json!(x)));
            if name == "get" { "data.get" } else { "data.remove" }
        }
        "ladder" => {
            put("symbol", Some(json!(word(1)?)));
            put("from", flags.get("--from").map(|x| json!(x)));
            "pnf.ladder"
        }
        "agents" => "agents.roster",
        "log" | "decisions" => {
            put("symbol", word(1).map(Value::from));
            put("limit", limit.map(Value::from));
            "agents.log"
        }
        "evals" => "agents.evals",
        "memory" => "agents.memory",
        "programs" => "programs.list",
        "funnel" => "programs.funnel",
        "program" => {
            put("target", Some(json!(word(1)?)));
            put("symbol", word(2).map(Value::from));
            "programs.show"
        }
        "theses" => "theses.list",
        "autonomy" => "autonomy.status",
        "atlas" => "research.atlas",
        "ledger" => "research.ledger",
        "scenarios" => {
            put("strategy", word(1).map(Value::from));
            "gates.scenarios"
        }
        name @ ("sim" | "shadow") => {
            put("symbol", Some(json!(word(1)?)));
            put("strategy", word(2).map(Value::from));
            if name == "sim" {
                put("from", flags.get("--from").map(|x| json!(x)));
                "gates.simulation"
            } else {
                "gates.shadow"
            }
        }
        "search" => {
            put("symbol", Some(json!(word(1)?)));
            put("k", limit.map(Value::from));
            "search.shapes"
        }
        _ => return None,
    };
    Some((method, Value::Object(params)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn command_lines_become_requests() {
        let request = |line: &str| request_of(&args(line));
        assert_eq!(request("status"), Some(("data.status", json!({}))));
        assert_eq!(
            request("bars AAPL --refresh"),
            Some(("data.bars", json!({ "symbol": "AAPL", "refresh": true })))
        );
        assert_eq!(
            request("news MSFT --limit 300"),
            Some(("data.news", json!({ "symbol": "MSFT", "limit": 300, "refresh": false })))
        );
        assert_eq!(
            request("decisions SPY --limit 300"),
            Some(("agents.log", json!({ "symbol": "SPY", "limit": 300 })))
        );
        assert_eq!(request("log --limit 120"), Some(("agents.log", json!({ "limit": 120 }))));
        assert_eq!(
            request("get bars AAPL --tf 1d --from 2024-01 --to 2024-03"),
            Some((
                "data.get",
                json!({ "kind": "bars", "symbol": "AAPL", "timeframe": "1d", "from": "2024-01", "to": "2024-03" })
            ))
        );
        assert_eq!(
            request("program pnf_trend@2 AAPL"),
            Some(("programs.show", json!({ "target": "pnf_trend@2", "symbol": "AAPL" })))
        );
        assert_eq!(request("assets"), Some(("data.assets", json!({ "query": "" }))));
        assert_eq!(request("funnel"), Some(("programs.funnel", json!({}))));
        assert_eq!(request("demo-ensure /tmp/x"), None);
        assert_eq!(request("bars"), None);
    }

    #[test]
    fn feed_events_come_back_as_the_feed_printed_them() {
        let trade = json!({ "jsonrpc": "2.0", "method": "market.trade",
            "params": { "s": "AAPL", "p": 1.5, "z": 10, "t": 2.0 } });
        assert_eq!(
            feed_event(&trade),
            Some(norsty_proto::feed::Event::Trade {
                symbol: "AAPL".into(),
                price: 1.5,
                size: 10.0,
                time: 2.0
            })
        );
        let odd = json!({ "jsonrpc": "2.0", "method": "log.error", "params": { "what": 1 } });
        assert!(
            matches!(feed_event(&odd), Some(norsty_proto::feed::Event::Error { what, .. }) if what.contains("does not read"))
        );
        let progress = json!({ "jsonrpc": "2.0", "method": "serve.progress", "params": {} });
        assert_eq!(feed_event(&progress), None);
        assert_eq!(
            feed_request(&json!({ "realtime": ["AAPL"] })),
            Some(("market.realtime", json!({ "symbols": ["AAPL"] })))
        );
        assert_eq!(feed_request(&json!({ "movers": true })), Some(("market.movers", json!({}))));
        assert_eq!(feed_request(&json!({ "other": 1 })), None);
    }

    /// A server in a thread over two pipes: it answers `echo` with its params, fails
    /// `fail`, notifies once, and ends on `bye` while `never` is still pending.
    #[test]
    fn replies_reach_their_callers_and_an_ended_server_fails_the_rest() {
        let (client_reads, server_writes) = std::io::pipe().unwrap();
        let (server_reads, client_writes) = std::io::pipe().unwrap();
        let server = std::thread::spawn(move || {
            let mut out = server_writes;
            for line in std::io::BufReader::new(server_reads).lines() {
                let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
                let id = request["id"].clone();
                let reply = match request["method"].as_str().unwrap_or_default() {
                    "echo" => json!({ "jsonrpc": "2.0", "id": id, "result": request["params"] }),
                    "fail" => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32602,
                        "message": "not a symbol", "data": { "kind": "bad_argument", "message": "not a symbol: !" } } }),
                    "bye" => return,
                    _ => continue,
                };
                writeln!(
                    out,
                    "{}",
                    json!({ "jsonrpc": "2.0", "method": "market.trade", "params": { "s": "AAPL" } })
                )
                .unwrap();
                writeln!(out, "{reply}").unwrap();
            }
        });
        let client = Client::over(std::io::BufReader::new(client_reads), client_writes, None);
        let echoed = client.call("echo", json!({ "x": 1 }));
        let failed = client.call("fail", json!({}));
        assert_eq!(echoed.recv().unwrap().unwrap(), json!({ "x": 1 }));
        let error = failed.recv().unwrap().unwrap_err();
        assert_eq!(
            (error.kind, error.message.as_str()),
            (ErrorKind::BadArgument, "not a symbol: !")
        );
        assert_eq!(client.drain().len(), 2);
        let never = client.call("never", json!({}));
        drop(client.call("bye", json!({})));
        server.join().unwrap();
        assert_eq!(never.recv().unwrap().unwrap_err().message, "norsty serve has ended");
        assert!(!client.alive());
        let late = client.call("echo", json!({}));
        assert!(late.recv().unwrap().is_err());
    }
}
