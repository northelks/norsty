//! The Terminal's client of `norsty serve` : requests by id over the child's stdin,
//! replies matched to their callers, notifications (the feed, progress) kept for the next
//! drain. A client whose server ended fails its pending calls and says it is dead; the app
//! starts a new one on the next call.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use norsty_proto::feed::Event;
use norsty_proto::methods::Method;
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

    /// Calls `M`; `deliver` gets its answer on the reader's thread.
    pub fn call<M: Method>(
        &self,
        params: &M::Params,
        deliver: impl FnOnce(Result<M::Answer, Error>) + Send + 'static,
    ) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        if !self.alive() {
            deliver(Err(ended()));
            return;
        }
        let read = |answer: Value| {
            serde_json::from_value(answer).map_err(|e| {
                Error::new(
                    ErrorKind::Internal,
                    format!("{}: an answer that does not read: {e}", M::NAME),
                )
            })
        };
        let deliver: Deliver = Box::new(move |answer| deliver(answer.and_then(read)));
        self.pending.lock().unwrap_or_else(PoisonError::into_inner).insert(id, deliver);
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": M::NAME, "params": params });
        if !self.send(&request) {
            let deliver = self.pending.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
            if let Some(deliver) = deliver {
                deliver(Err(ended()));
            }
        }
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
pub fn feed_event(notification: Value) -> Option<Event> {
    if notification["method"] == "serve.progress" {
        return None;
    }
    let text = notification.to_string();
    Some(serde_json::from_value(notification).unwrap_or_else(|e| Event::Error {
        what: format!("an event that does not read ({e})"),
        detail: text,
    }))
}
