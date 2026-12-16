//! The feed inside `serve` (plan A3): the live link to Alpaca, or the demo's played
//! session, started on the first `market.*` call. Its events become notifications, named
//! by their kind (`docs/design/api.md` §2).

use std::sync::mpsc::Sender;

use norsty_proto::{Error, ErrorKind};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::Out;

/// The feed of one server: started once, ended when the server's input ends.
#[derive(Debug)]
pub struct Feed {
    out: Out,
    commands: Mutex<Option<Sender<Value>>>,
}

/// The notification a feed event becomes.
#[must_use]
pub fn notification(event: &Value) -> Value {
    let mut params = event.clone();
    let kind = params
        .as_object_mut()
        .and_then(|fields| fields.remove("k"))
        .and_then(|k| k.as_str().map(str::to_owned))
        .unwrap_or_default();
    let method = match kind.as_str() {
        "t" => "market.trade".to_owned(),
        "b" => "market.bar".to_owned(),
        "snap" => "market.snapshot".to_owned(),
        "movers" => "market.movers".to_owned(),
        "stream" => "market.stream".to_owned(),
        "session" => "market.session".to_owned(),
        "realtime" => "market.realtime".to_owned(),
        "account" => "paper.account".to_owned(),
        "positions" => "paper.positions".to_owned(),
        "orders" => "paper.orders".to_owned(),
        "error" => "log.error".to_owned(),
        other => format!("feed.{other}"),
    };
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

impl Feed {
    #[must_use]
    pub const fn new(out: Out) -> Self {
        Self { out, commands: Mutex::new(None) }
    }

    /// Gives the feed a command (`{"realtime": […]}`, `{"snapshots": […]}`,
    /// `{"movers": true}`), starting it on the first.
    pub fn command(&self, command: Value) -> Result<(), Error> {
        let mut commands = self.commands.lock();
        if commands.is_none() {
            let out = self.out.clone();
            if !crate::feed::set_sink(Box::new(move |event| out.send(&notification(event)))) {
                return Err(Error::new(ErrorKind::Internal, "the feed was started before"));
            }
            let (sender, receiver) = std::sync::mpsc::channel();
            let out = self.out.clone();
            std::thread::spawn(move || {
                if let Err(error) = crate::feed::run_with(receiver) {
                    out.send(&notification(
                        &json!({ "k": "error", "what": "feed", "detail": format!("{error:#}") }),
                    ));
                }
            });
            *commands = Some(sender);
        }
        let sent = commands.as_ref().map(|sender| sender.send(command));
        match sent {
            Some(Ok(())) => Ok(()),
            Some(Err(_)) | None => Err(Error::new(ErrorKind::Internal, "the feed has ended")),
        }
    }

    /// Ends the feed: it stops at its next look for commands.
    pub fn stop(&self) {
        drop(self.commands.lock().take());
    }
}
