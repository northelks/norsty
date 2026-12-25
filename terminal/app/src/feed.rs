//! The Terminal's link to the core: one `norsty serve` child, its stdin closing when we quit,
//! so nothing keeps streaming after the Terminal. The live market comes as its notifications
//! ([`Feed`]); reads and downloads as its answers ([`call`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};

use crate::data::client::Client;
use norsty_proto::data::BarColumns;
use norsty_proto::methods::{MarketMovers, MarketRealtime, MarketSnapshots, Method};
use norsty_proto::params::{Nothing, Symbols};

use crate::hub::norsty_bin;

/// An answer of the core, or the error's message.
pub type Answer<T> = Result<T, String>;

/// The live link, its feed started by the first command; its events leave [`Feed::drain`]
/// typed.
pub struct Feed {
    client: Arc<Client>,
    /// A command failed: the feed inside the server ended (it starts once a process).
    ended: Arc<AtomicBool>,
}

impl Feed {
    /// The server's feed; `None` when the binary cannot start.
    pub fn start() -> Option<Self> {
        Some(Self { client: server()?, ended: Arc::default() })
    }

    /// The symbols on the market data stream from now on.
    pub fn realtime(&self, symbols: &[String]) {
        self.send::<MarketRealtime>(&Symbols { symbols: symbols.to_vec() });
    }

    /// Asks for the last price and the day so far of `symbols`.
    pub fn snapshots(&self, symbols: &[String]) {
        self.send::<MarketSnapshots>(&Symbols { symbols: symbols.to_vec() });
    }

    /// Asks for the day's movers.
    pub fn movers(&self) {
        self.send::<MarketMovers>(&Nothing {});
    }

    fn send<M: Method>(&self, params: &M::Params) {
        let ended = Arc::clone(&self.ended);
        self.client.call::<M>(params, move |answer| {
            if let Err(e) = answer {
                eprintln!("feed: {}", e.message);
                // Its server cannot start the feed again: the next start takes a new one.
                ended.store(true, Ordering::Relaxed);
                restart_server();
            }
        });
    }

    pub fn drain(&self) -> Vec<norsty_proto::feed::Event> {
        self.client.drain().into_iter().filter_map(crate::data::client::feed_event).collect()
    }

    /// Whether the feed still runs.
    pub fn alive(&self) -> bool {
        self.client.alive() && !self.ended.load(Ordering::Relaxed)
    }
}

/// The `norsty serve` child, started on first use and again after it ended.
static SERVER: Mutex<Option<Arc<Client>>> = Mutex::new(None);

/// The server, started when there is none or it ended; `None` when the binary cannot start.
fn server() -> Option<Arc<Client>> {
    let mut running = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(client) = running.as_ref().filter(|c| c.alive()) {
        return Some(Arc::clone(client));
    }
    let client = Client::spawn(crate::hub::norsty())
        .map_err(|e| eprintln!("serve: cannot start norsty serve: {e}"))
        .ok()?;
    let client = Arc::new(client);
    *running = Some(Arc::clone(&client));
    Some(client)
}

/// Lets the server go, so the next call starts one that reads the settings anew (new keys).
pub fn restart_server() {
    // Taken out first: dropping the client waits for its child, not under the lock.
    let old = SERVER.lock().unwrap_or_else(PoisonError::into_inner).take();
    drop(old);
}

/// Calls `M` of the core; the answer comes on the receiver.
pub fn call<M: Method>(params: &M::Params) -> Receiver<Answer<M::Answer>> {
    let (tx, rx) = channel();
    let Some(client) = server() else {
        drop(tx.send(Err(format!("cannot start {} serve", norsty_bin().display()))));
        return rx;
    };
    client.call::<M>(params, move |answer| {
        // The asker may have gone; then nobody wants the answer.
        drop(tx.send(answer.map_err(|e| e.message)));
    });
    rx
}

/// The bars of a wire answer's columns; a column shorter than the closes falls back to
/// the close.
pub fn bars_of(columns: &BarColumns) -> Vec<crate::data::Bar> {
    let c = &columns.close;
    (0..columns.time.len().min(c.len()))
        .map(|i| crate::data::Bar {
            t: columns.time[i],
            o: columns.open.get(i).copied().unwrap_or(c[i]),
            h: columns.high.get(i).copied().unwrap_or(c[i]),
            l: columns.low.get(i).copied().unwrap_or(c[i]),
            c: c[i],
            v: columns.volume.get(i).copied().unwrap_or(0.0),
        })
        .collect()
}
