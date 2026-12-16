//! The live link to Alpaca inside `norsty serve` (2026-11-30, a command of its own until
//! A7), all Alpaca and TLS code staying in the platform.
//!
//! Commands come from `serve`'s `market.*` calls, one JSON object each:
//! - `{"realtime": ["AAPL", …]}`: the symbols on the market data stream (at most 30, the
//!   free plan's limit); the rest are dropped from the stream.
//! - `{"snapshots": ["MSFT", …]}`: one snapshot each (last price, day bar, previous close).
//! - `{"movers": true}`: the day's gainers, the last 15 minutes' gainers and the most
//!   traded by volume.
//!
//! Events go to the sink `serve` set, which makes them notifications (`k` names the kind): `stream` (the stream's state),
//! `t` (a trade, at most four a second per symbol), `b` (a finished minute bar), `snap`,
//! `movers`, and every three seconds `account`, `positions` and `orders` of the paper
//! account. Read only: the feed never sends an order. It ends when its commands' sender goes.

use std::collections::{BTreeSet, HashMap};
use std::io::Write as _;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, OnceLock};

use norsty_alpaca::stream::{MarketStream, StreamEvent};
use serde_json::{Value, json};
use std::sync::Mutex;

const MAX_REALTIME: usize = 30;

/// Where events go when not to stdout: `norsty serve` turns them into notifications.
type Sink = Box<dyn Fn(&Value) + Send + Sync>;
static SINK: OnceLock<Sink> = OnceLock::new();

/// Sends the feed's events to `sink` from now on; `false` when a sink was set before.
pub fn set_sink(sink: Sink) -> bool {
    SINK.set(sink).is_ok()
}

pub(crate) fn emit(v: &Value) {
    if let Some(sink) = SINK.get() {
        sink(v);
        return;
    }
    let mut out = std::io::stdout().lock();
    // A closed pipe means the Terminal is gone; the stdin side ends the process.
    if writeln!(out, "{v}").and_then(|()| out.flush()).is_err() {
        std::process::exit(0);
    }
}

struct Http {
    client: reqwest::Client,
    key: String,
    secret: String,
    data: String,
    paper: String,
    feed: String,
}

impl Http {
    async fn get(&self, url: &str, q: &[(&str, String)]) -> Result<Value, String> {
        let r = self
            .client
            .get(url)
            .query(q)
            .header("APCA-API-KEY-ID", &self.key)
            .header("APCA-API-SECRET-KEY", &self.secret)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let code = r.status().as_u16();
        let v: Value = r.json().await.unwrap_or(Value::Null);
        if code >= 400 {
            return Err(format!("{code}: {}", v["message"].as_str().unwrap_or("refused")));
        }
        Ok(v)
    }

    async fn snapshots(&self, symbols: &[String]) {
        for chunk in symbols.chunks(100) {
            let url = format!("{}/v2/stocks/snapshots", self.data);
            match self.get(&url, &[("symbols", chunk.join(",")), ("feed", self.feed.clone())]).await
            {
                Ok(v) => {
                    for (sym, s) in v.as_object().into_iter().flatten() {
                        let px = s["latestTrade"]["p"].as_f64().or(s["dailyBar"]["c"].as_f64());
                        emit(&json!({
                            "k": "snap", "s": sym, "px": px,
                            "prev": s["prevDailyBar"]["c"], "open": s["dailyBar"]["o"],
                            "high": s["dailyBar"]["h"], "low": s["dailyBar"]["l"],
                            "vol": s["dailyBar"]["v"], "prev_vol": s["prevDailyBar"]["v"],
                            "bid": s["latestQuote"]["bp"], "ask": s["latestQuote"]["ap"],
                            "t": s["latestTrade"]["t"],
                        }));
                    }
                }
                Err(e) => emit(&json!({"k": "error", "what": "snapshots", "detail": e})),
            }
        }
    }

    /// The day's gainers and most traded (Alpaca's screener), and the gainers of the last
    /// 15 minutes among those, from their minute bars.
    async fn movers(&self) {
        let movers = self
            .get(&format!("{}/v1beta1/screener/stocks/movers", self.data), &[("top", "30".into())])
            .await;
        let actives = self
            .get(
                &format!("{}/v1beta1/screener/stocks/most-actives", self.data),
                &[("by", "volume".into()), ("top", "40".into())],
            )
            .await;
        let (movers, actives) = match (movers, actives) {
            (Ok(m), Ok(a)) => (m, a),
            (Err(e), _) | (_, Err(e)) => {
                emit(&json!({"k": "error", "what": "movers", "detail": e}));
                return;
            }
        };
        let day: Vec<Value> = movers["gainers"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|g| json!({"s": g["symbol"], "chg": g["percent_change"].as_f64().map(|p| p / 100.0), "px": g["price"]}))
            .collect();
        let volume: Vec<Value> = actives["most_actives"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|g| json!({"s": g["symbol"], "v": g["volume"], "n": g["trade_count"]}))
            .collect();
        let pool: BTreeSet<String> =
            day.iter().chain(&volume).filter_map(|x| x["s"].as_str().map(str::to_string)).collect();
        let pool: Vec<String> = pool.into_iter().collect();
        let start = jiff::Timestamp::now()
            .checked_sub(jiff::SignedDuration::from_mins(20))
            .map_or_else(|_| String::new(), |t| t.strftime("%Y-%m-%dT%H:%M:%SZ").to_string());
        let mut m15: Vec<Value> = Vec::new();
        if !pool.is_empty()
            && let Ok(b) = self
                .get(
                    &format!("{}/v2/stocks/bars", self.data),
                    &[
                        ("symbols", pool.join(",")),
                        ("timeframe", "1Min".into()),
                        ("start", start),
                        ("feed", self.feed.clone()),
                        ("limit", "10000".into()),
                    ],
                )
                .await
        {
            for (sym, bars) in b["bars"].as_object().into_iter().flatten() {
                let Some(list) = bars.as_array() else { continue };
                let closes: Vec<f64> = list.iter().filter_map(|x| x["c"].as_f64()).collect();
                if closes.len() < 2 {
                    continue;
                }
                let first = closes[closes.len().saturating_sub(16)];
                let last = closes[closes.len() - 1];
                if first > 0.0 {
                    m15.push(json!({"s": sym, "chg": last / first - 1.0, "px": last}));
                }
            }
        }
        m15.sort_by(|a, b| {
            b["chg"].as_f64().unwrap_or(0.0).total_cmp(&a["chg"].as_f64().unwrap_or(0.0))
        });
        m15.truncate(30);
        emit(&json!({"k": "movers", "day": day, "m15": m15, "volume": volume}));
    }

    async fn account(&self) {
        let a = self.get(&format!("{}/v2/account", self.paper), &[]).await;
        match a {
            Ok(a) => emit(&json!({"k": "account", "account": a})),
            Err(e) => {
                emit(&json!({"k": "error", "what": "account", "detail": e}));
                return;
            }
        }
        if let Ok(p) = self.get(&format!("{}/v2/positions", self.paper), &[]).await {
            emit(&json!({"k": "positions", "list": p}));
        }
        if let Ok(o) = self
            .get(
                &format!("{}/v2/orders", self.paper),
                &[("status", "all".into()), ("limit", "80".into()), ("direction", "desc".into())],
            )
            .await
        {
            emit(&json!({"k": "orders", "list": o}));
        }
    }
}

/// The feed on commands from `commands`, until their sender is gone.
pub fn run_with(commands: Receiver<Value>) -> anyhow::Result<()> {
    let s = norsty_core::config::Settings::load();
    // A demo store plays its own synthetic session: live bars of real symbols would mix
    // into its charts.
    if norsty_data::demo::is_demo(&s.data) {
        return crate::feed_demo::run(&s.data, &commands);
    }
    let Some((key, secret)) = s.alpaca_keys() else {
        emit(
            &json!({"k": "stream", "state": "off", "detail": "no Alpaca keys: Settings → Alpaca"}),
        );
        return Ok(());
    };
    norsty_core::tls();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let http = Arc::new(Http {
        client: reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).build()?,
        key: key.clone(),
        secret: secret.clone(),
        data: s.alpaca_data_url.trim_end_matches('/').to_string(),
        paper: s.alpaca_paper_url.trim_end_matches('/').to_string(),
        feed: s.feed.clone(),
    });
    let url = format!("{}/{}", s.stream_url.trim_end_matches('/'), s.feed);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
    // The commands into the runtime; when their sender goes, so does `tx`, and the loop ends.
    std::thread::spawn(move || {
        while let Ok(v) = commands.recv() {
            if tx.send(v).is_err() {
                break;
            }
        }
    });
    rt.block_on(async move {
        let last: Arc<Mutex<HashMap<String, f64>>> = Arc::default();
        let sink = {
            let last = last.clone();
            move |e: StreamEvent| match e {
                StreamEvent::Trade { symbol, price, size, t } => {
                    {
                        let Ok(mut g) = last.lock() else { return };
                        let prev = g.entry(symbol.clone()).or_insert(0.0);
                        if t - *prev < 0.25 {
                            return;
                        }
                        *prev = t;
                    }
                    emit(&json!({"k": "t", "s": symbol, "p": price, "z": size, "t": t}));
                }
                StreamEvent::Bar { symbol, t, ohlcv, .. } => emit(&json!({
                    "k": "b", "s": symbol, "t": t,
                    "o": ohlcv[0], "h": ohlcv[1], "l": ohlcv[2], "c": ohlcv[3], "v": ohlcv[4],
                })),
                StreamEvent::Status { state, detail } => {
                    emit(&json!({"k": "stream", "state": state, "detail": detail}))
                }
                StreamEvent::Quote { .. } => {}
            }
        };
        let stream = norsty_alpaca::stream::AlpacaStream::new(&url, &key, &secret);
        let control = match stream.subscribe(&[], Box::new(sink)) {
            Ok(c) => Some(c),
            Err(e) => {
                emit(&json!({"k": "stream", "state": "error", "detail": e}));
                None
            }
        };
        let mut on: BTreeSet<String> = BTreeSet::new();
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(3));
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    let h = http.clone();
                    tokio::spawn(async move { h.account().await });
                }
                cmd = rx.recv() => {
                    let Some(cmd) = cmd else { return };
                    let list = |k: &str| -> Vec<String> {
                        cmd[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_uppercase)).collect()
                    };
                    if cmd.get("realtime").is_some() {
                        let want: BTreeSet<String> = list("realtime")
                            .into_iter()
                            .filter(|s| !s.is_empty() && s.len() <= 10 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'))
                            .take(MAX_REALTIME)
                            .collect();
                        if let Some(c) = &control {
                            let gone: Vec<String> = on.difference(&want).cloned().collect();
                            let new: Vec<String> = want.difference(&on).cloned().collect();
                            if !gone.is_empty() { c.remove(&gone); }
                            if !new.is_empty() { c.add(&new); }
                        }
                        on = want;
                        emit(&json!({"k": "realtime", "symbols": on}));
                    }
                    if cmd.get("snapshots").is_some() {
                        let syms = list("snapshots");
                        let h = http.clone();
                        tokio::spawn(async move { h.snapshots(&syms).await });
                    }
                    if cmd.get("movers").is_some() {
                        let h = http.clone();
                        tokio::spawn(async move { h.movers().await });
                    }
                }
            }
        }
    });
    Ok(())
}
