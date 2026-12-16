//! The Terminal's links to the core (plan A5): one `norsty serve` child per store, its
//! stdin closing when we quit, so nothing keeps streaming after the Terminal. The live
//! market comes as the market server's notifications ([`Feed`]); reads and downloads as its
//! answers ([`data`]), with a one-shot `norsty data …` for a call `serve` does not answer.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use nt_data::serve::Client;

use nt_data::proto::data::BarColumns;
use serde_json::Value;

use crate::hub::norsty_bin;

/// The live link: the market store's `serve`, its feed started by the first command; its
/// events come as notifications and leave [`Feed::drain`] as typed events.
pub struct Feed {
    client: Arc<Client>,
    /// A command failed: the feed inside the server ended (it starts once a process).
    ended: Arc<AtomicBool>,
}

impl Feed {
    /// The feed of the market's server; `None` when the binary cannot start.
    pub fn start() -> Option<Self> {
        Some(Self { client: server(crate::hub::Store::Market)?, ended: Arc::default() })
    }

    pub fn send(&mut self, v: &Value) {
        let Some((method, params)) = nt_data::serve::feed_request(v) else { return };
        let ended = Arc::clone(&self.ended);
        let store = crate::hub::data_dir(crate::hub::Store::Market);
        self.client.call_with(
            method,
            params,
            Box::new(move |answer| {
                if let Err(e) = answer {
                    eprintln!("feed: {}", e.message);
                    // Its server cannot start the feed again: the next start takes a new one.
                    ended.store(true, Ordering::Relaxed);
                    forget(store.as_ref());
                }
            }),
        );
    }

    pub fn drain(&self) -> Vec<nt_data::proto::feed::Event> {
        self.client.drain().iter().filter_map(nt_data::serve::feed_event).collect()
    }

    /// Whether the feed still runs.
    pub fn alive(&mut self) -> bool {
        self.client.alive() && !self.ended.load(Ordering::Relaxed)
    }
}

/// The `norsty serve` children by the store they serve, started on first use and again
/// after one ended (plan A5).
type Servers = HashMap<Option<PathBuf>, Arc<Client>>;
static SERVERS: OnceLock<Mutex<Servers>> = OnceLock::new();

/// The server of `store`, started when there is none or it ended; `None` when the binary
/// cannot start.
fn server(store: crate::hub::Store) -> Option<Arc<Client>> {
    let key = crate::hub::data_dir(store);
    let mut servers =
        SERVERS.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(client) = servers.get(&key).filter(|c| c.alive()) {
        return Some(Arc::clone(client));
    }
    let client = Client::spawn(crate::hub::norsty(store))
        .map_err(|e| eprintln!("serve: cannot start norsty serve: {e}"))
        .ok()?;
    let client = Arc::new(client);
    servers.insert(key, Arc::clone(&client));
    Some(client)
}

/// Drops the server of `store` from the pool, so the next call starts a new one.
fn forget(store: Option<&PathBuf>) {
    if let Some(servers) = SERVERS.get() {
        servers.lock().unwrap_or_else(PoisonError::into_inner).remove(&store.cloned());
    }
}

/// Ends every server, so the next call starts one that reads the settings anew (new keys).
pub fn restart_servers() {
    if let Some(servers) = SERVERS.get() {
        servers.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }
}

/// Calls `method` on the server of `store`; the answer, or the error's message, comes on
/// the receiver.
pub fn call(
    store: crate::hub::Store,
    method: &str,
    params: Value,
) -> Receiver<Result<Value, String>> {
    let (tx, rx) = channel();
    let Some(client) = server(store) else {
        drop(tx.send(Err(format!("cannot start {} serve", norsty_bin().display()))));
        return rx;
    };
    client.call_with(
        method,
        params,
        Box::new(move |answer| {
            // The asker may have gone; then nobody wants the answer.
            drop(tx.send(answer.map_err(|e| e.message)));
        }),
    );
    rx
}

/// The answer of a `norsty data <args>` line from the store's server, which takes every
/// call the Terminal makes (`nt_data::serve::request_of`).
pub fn data(args: Vec<String>) -> Receiver<Result<Value, String>> {
    match nt_data::serve::request_of(&args) {
        Some((method, params)) => call(crate::hub::store_of(&args), method, params),
        None => {
            let (tx, rx) = channel();
            drop(tx.send(Err(format!("serve answers no `norsty data {}`", args.join(" ")))));
            rx
        }
    }
}

/// `norsty data` with string arguments.
pub fn data_of(args: &[&str]) -> Receiver<Result<Value, String>> {
    data(args.iter().map(|s| s.to_string()).collect())
}

/// The bars of a wire answer's columns; a column shorter than the closes falls back to
/// the close.
pub fn bars_of(columns: &BarColumns) -> Vec<nt_data::Bar> {
    let c = &columns.close;
    (0..columns.time.len().min(c.len()))
        .map(|i| nt_data::Bar {
            t: columns.time[i],
            o: columns.open.get(i).copied().unwrap_or(c[i]),
            h: columns.high.get(i).copied().unwrap_or(c[i]),
            l: columns.low.get(i).copied().unwrap_or(c[i]),
            c: c[i],
            v: columns.volume.get(i).copied().unwrap_or(0.0),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use nt_data::proto::data::BarColumns;

    use super::bars_of;

    /// A short column falls back to the close; volume to nothing; bars stop at the shorter
    /// of the times and the closes.
    #[test]
    fn short_columns_fall_back_to_the_close() {
        let columns = BarColumns {
            time: vec![1, 2, 3],
            open: vec![10.0],
            high: vec![11.0, 12.0],
            low: Vec::new(),
            close: vec![10.5, 11.5],
            volume: vec![100.0],
        };
        let bars = bars_of(&columns);
        assert_eq!(bars.len(), 2);
        assert_eq!((bars[0].o, bars[0].h, bars[0].l, bars[0].v), (10.0, 11.0, 10.5, 100.0));
        assert_eq!((bars[1].o, bars[1].h, bars[1].l, bars[1].v), (11.5, 12.0, 11.5, 0.0));
    }
}
