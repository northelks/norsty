//! The feed inside `serve`: the live link to Alpaca, or the demo's played session, started
//! on the first `market.*` call. Its events go out as notifications.

use std::sync::mpsc::Sender;

use norsty_proto::feed::Event;
use norsty_proto::{Error, ErrorKind};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::Out;

/// What the `market.*` calls ask of the feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// The symbols to stream trades and bars for: the whole set, not a change.
    Realtime(Vec<String>),
    /// One snapshot each, now.
    Snapshots(Vec<String>),
    Movers,
}

/// Where the feed's events go.
#[derive(Debug, Clone)]
pub struct Events(Out);

impl Events {
    pub fn send(&self, event: &Event) {
        match serde_json::to_value(event) {
            Ok(Value::Object(mut message)) => {
                message.insert("jsonrpc".to_owned(), json!("2.0"));
                self.0.send(&Value::Object(message));
            }
            Ok(other) => eprintln!("serve: an event that is no object: {other}"),
            Err(error) => eprintln!("serve: an event did not write: {error}"),
        }
    }

    pub fn error(&self, what: &str, detail: &dyn std::fmt::Display) {
        self.send(&Event::Error { what: what.to_owned(), detail: detail.to_string() });
    }
}

/// The feed of one server: started once, ended when the server's input ends.
#[derive(Debug)]
pub struct Feed {
    events: Events,
    commands: Mutex<Option<Sender<Command>>>,
}

impl Feed {
    #[must_use]
    pub const fn new(out: Out) -> Self {
        Self { events: Events(out), commands: Mutex::new(None) }
    }

    /// Gives the feed a command, starting it on the first.
    pub fn command(&self, command: Command) -> Result<(), Error> {
        let mut commands = self.commands.lock();
        let sender = commands.get_or_insert_with(|| {
            let (sender, receiver) = std::sync::mpsc::channel();
            let events = self.events.clone();
            std::thread::spawn(move || {
                if let Err(error) = crate::serve::live::run(receiver, &events) {
                    events.error("feed", &format!("{error:#}"));
                }
            });
            sender
        });
        sender.send(command).map_err(|_| Error::new(ErrorKind::Internal, "the feed has ended"))
    }

    /// Ends the feed: it stops at its next look for commands.
    pub fn stop(&self) {
        drop(self.commands.lock().take());
    }
}
