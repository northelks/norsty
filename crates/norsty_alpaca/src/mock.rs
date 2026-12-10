//! The mocked Alpaca Trading API (an axum server on 127.0.0.1): what the tests and the
//! fault drills run against, never a real account. It keeps orders and positions in memory,
//! fills market orders at once at the symbol's set price (a bracket's or OTO's legs then
//! wait: the stop `held`, the target `new`), refuses a repeated `client_order_id` with 422
//! like Alpaca, replaces a stop with a new order, and can be told to misbehave: answer every
//! call with 503, lose the answer of the next order after accepting it, refuse to cancel chosen orders, or
//! run its clock off.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch};
use axum::{Json, Router};
use parking_lot::Mutex;
use serde_json::{Value, json};

#[derive(Debug, Default)]
pub struct MockState {
    pub orders: Vec<Value>,
    pub positions: HashMap<String, (f64, f64)>,
    pub prices: HashMap<String, f64>,
    pub clock_offset_ms: i64,
    /// Every call answers 503.
    pub down: bool,
    /// The next accepted order's answer is lost (a 504 after the order is kept).
    pub lose_next_answer: bool,
    /// How many `POST /v2/orders` arrived (accepted or not).
    pub submits: usize,
    /// X10, the broker's faults: market orders fill only this share (a partial fill).
    pub partial: Option<f64>,
    /// The next order is rejected with this reason (403, as Alpaca's risk checks).
    pub reject_next: Option<String>,
    /// Symbols halted by the exchange: orders for them are refused (422).
    pub halted: Vec<String>,
    /// Orders whose cancel fails (500), as a broker that cannot cancel one order.
    pub refuse_cancel: Vec<String>,
    next: u64,
}

impl MockState {
    fn id(&mut self) -> String {
        self.next += 1;
        format!("mock-{:06}", self.next)
    }
}

/// A running mocked API.
#[derive(Debug, Clone)]
pub struct MockAlpaca {
    pub url: String,
    pub state: Arc<Mutex<MockState>>,
}

type St = Arc<Mutex<MockState>>;

fn err(code: StatusCode, msg: &str) -> Response {
    (code, Json(json!({"message": msg}))).into_response()
}

fn num(v: &Value) -> f64 {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0)
}

fn now(s: &MockState) -> String {
    let t = jiff::Timestamp::from_millisecond(
        norsty_core::clock::Clock::now_ms(&norsty_core::clock::SystemClock) + s.clock_offset_ms,
    )
    .unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    t.to_string()
}

fn open(o: &Value) -> bool {
    matches!(o["status"].as_str(), Some("new" | "accepted" | "held" | "partially_filled"))
}

async fn clock(State(st): State<St>) -> Response {
    let s = st.lock();
    if s.down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    let t = now(&s);
    Json(json!({"timestamp": t, "is_open": true, "next_open": t, "next_close": t})).into_response()
}

async fn submit(State(st): State<St>, Json(b): Json<Value>) -> Response {
    let mut s = st.lock();
    s.submits += 1;
    if s.down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    let cid = b["client_order_id"].as_str().unwrap_or("").to_string();
    if !cid.is_empty() && s.orders.iter().any(|o| o["client_order_id"] == cid.as_str()) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "client_order_id must be unique");
    }
    let symbol = b["symbol"].as_str().unwrap_or("").to_uppercase();
    if let Some(why) = s.reject_next.take() {
        return err(StatusCode::FORBIDDEN, &why);
    }
    if s.halted.contains(&symbol) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, &format!("{symbol} is halted"));
    }
    let qty = num(&b["qty"]);
    let side = b["side"].as_str().unwrap_or("buy").to_string();
    let kind = b["type"].as_str().unwrap_or("market").to_string();
    let class = b["order_class"].as_str().unwrap_or("simple").to_string();
    let price = s.prices.get(&symbol).copied().unwrap_or(100.0);
    let fills = kind == "market";
    // A partial fill keeps the rest open; the legs protect what filled (as Alpaca's do).
    let part =
        s.partial.filter(|f| fills && *f > 0.0 && *f < 1.0).map(|f| (qty * f).floor().max(1.0));
    let filled = part.unwrap_or(if fills { qty } else { 0.0 });
    let id = s.id();
    let mut o = json!({
        "id": id, "client_order_id": cid, "symbol": symbol, "side": side, "qty": format!("{qty}"),
        "filled_qty": format!("{filled}"),
        "status": if part.is_some() { "partially_filled" } else if fills { "filled" } else { "new" }, "type": kind, "order_class": class,
        "limit_price": b["limit_price"], "stop_price": b["stop_price"], "legs": Value::Null,
    });
    let exit = if side == "buy" { "sell" } else { "buy" };
    let mut legs = Vec::new();
    if !b["stop_loss"]["stop_price"].is_null() {
        let sp = num(&b["stop_loss"]["stop_price"]);
        let lid = s.id();
        legs.push(json!({"id": lid, "client_order_id": format!("leg-{lid}"), "symbol": symbol, "side": exit, "qty": format!("{qty}"), "filled_qty": "0", "status": "held", "type": "stop", "order_class": class, "stop_price": format!("{sp:.2}")}));
    }
    if b["take_profit"]["limit_price"].is_string() || b["take_profit"]["limit_price"].is_number() {
        let tp = num(&b["take_profit"]["limit_price"]);
        let lid = s.id();
        legs.push(json!({"id": lid, "client_order_id": format!("leg-{lid}"), "symbol": symbol, "side": exit, "qty": format!("{qty}"), "filled_qty": "0", "status": "new", "type": "limit", "order_class": class, "limit_price": format!("{tp:.2}")}));
    }
    if !legs.is_empty() {
        o["legs"] = json!(legs);
    }
    if fills {
        let signed = if side == "buy" { filled } else { -filled };
        let e = s.positions.entry(symbol.clone()).or_insert((0.0, price));
        e.0 += signed;
        e.1 = price;
        if e.0.abs() < 1e-9 {
            s.positions.remove(&symbol);
        }
    }
    s.orders.push(o.clone());
    if s.lose_next_answer {
        s.lose_next_answer = false;
        return err(StatusCode::GATEWAY_TIMEOUT, "the answer was lost");
    }
    Json(o).into_response()
}

#[derive(serde::Deserialize)]
struct ByCid {
    client_order_id: String,
}

async fn by_cid(State(st): State<St>, Query(q): Query<ByCid>) -> Response {
    let s = st.lock();
    if s.down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    match s.orders.iter().find(|o| o["client_order_id"] == q.client_order_id.as_str()) {
        Some(o) => Json(o.clone()).into_response(),
        None => err(StatusCode::NOT_FOUND, "order not found"),
    }
}

/// Open orders: open parents with their legs, and the open legs of filled parents (as
/// Alpaca lists them nested under the parent).
async fn list(State(st): State<St>) -> Response {
    let s = st.lock();
    if s.down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    let out: Vec<Value> = s
        .orders
        .iter()
        .filter(|o| open(o) || o["legs"].as_array().is_some_and(|l| l.iter().any(open)))
        .map(|o| {
            let mut o = o.clone();
            if let Some(l) = o["legs"].as_array() {
                o["legs"] = json!(l.iter().filter(|x| open(x)).cloned().collect::<Vec<_>>());
            }
            o
        })
        .collect();
    Json(out).into_response()
}

async fn positions(State(st): State<St>) -> Response {
    let s = st.lock();
    if s.down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    let v: Vec<Value> = s.positions.iter().map(|(k, (q, p))| json!({"symbol": k, "qty": format!("{q}"), "avg_entry_price": format!("{p}")})).collect();
    Json(v).into_response()
}

/// Finds an order or leg by id, mutably.
fn find<'a>(orders: &'a mut [Value], id: &str) -> Option<&'a mut Value> {
    for o in orders.iter_mut() {
        if o["id"] == id {
            return Some(o);
        }
        if let Some(l) = o["legs"].as_array_mut()
            && let Some(x) = l.iter_mut().find(|x| x["id"] == id)
        {
            return Some(x);
        }
    }
    None
}

async fn replace(State(st): State<St>, Path(id): Path<String>, Json(b): Json<Value>) -> Response {
    let mut s = st.lock();
    if s.down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    let new_id = s.id();
    let Some(o) = find(&mut s.orders, &id) else {
        return err(StatusCode::NOT_FOUND, "order not found");
    };
    if !open(o) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "order is not open");
    }
    // Alpaca replaces with a new order id; the stop keeps protecting the position.
    o["id"] = json!(new_id);
    if let Some(sp) = b.get("stop_price") {
        o["stop_price"] = sp.clone();
    }
    let v = o.clone();
    Json(v).into_response()
}

async fn cancel(State(st): State<St>, Path(id): Path<String>) -> Response {
    let mut s = st.lock();
    if s.down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    if s.refuse_cancel.contains(&id) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "cannot cancel");
    }
    let Some(o) = find(&mut s.orders, &id) else {
        return err(StatusCode::NOT_FOUND, "order not found");
    };
    o["status"] = json!("canceled");
    if let Some(l) = o["legs"].as_array_mut() {
        for x in l {
            x["status"] = json!("canceled");
        }
    }
    StatusCode::NO_CONTENT.into_response()
}

/// The account: cash 100,000 less what the positions cost, equity at the set prices.
async fn account(State(st): State<St>) -> Response {
    let s = st.lock();
    if s.down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    let cost: f64 = s.positions.values().map(|(q, p)| q * p).sum();
    let value: f64 =
        s.positions.iter().map(|(k, (q, p))| q * s.prices.get(k).copied().unwrap_or(*p)).sum();
    let cash = 100_000.0 - cost;
    Json(json!({
        "id": "mock-account", "status": "ACTIVE", "currency": "USD",
        "cash": format!("{cash:.2}"), "equity": format!("{:.2}", cash + value),
        "last_equity": "100000", "buying_power": format!("{:.2}", 2.0 * cash),
        "daytrade_count": 0, "pattern_day_trader": false, "trading_blocked": false,
    }))
    .into_response()
}

/// Every symbol is a tradable US stock, except the halted ones.
async fn asset(State(st): State<St>, Path(symbol): Path<String>) -> Response {
    let s = st.lock();
    if s.down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    let symbol = symbol.to_uppercase();
    Json(json!({
        "symbol": symbol, "class": "us_equity", "exchange": "NASDAQ",
        "tradable": !s.halted.contains(&symbol), "fractionable": true, "shortable": true,
        "easy_to_borrow": true,
    }))
    .into_response()
}

/// Closes a position at market after cancelling its open orders (`cancel_orders=true`).
async fn close_position(State(st): State<St>, Path(symbol): Path<String>) -> Response {
    let mut s = st.lock();
    if s.down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    let symbol = symbol.to_uppercase();
    let Some((qty, _)) = s.positions.remove(&symbol) else {
        return err(StatusCode::NOT_FOUND, "position does not exist");
    };
    for o in s.orders.iter_mut().filter(|o| o["symbol"] == symbol.as_str()) {
        if open(o) {
            o["status"] = json!("canceled");
        }
        if let Some(l) = o["legs"].as_array_mut() {
            for x in l.iter_mut().filter(|x| open(x)) {
                x["status"] = json!("canceled");
            }
        }
    }
    let id = s.id();
    let side = if qty > 0.0 { "sell" } else { "buy" };
    let o = json!({
        "id": id, "client_order_id": format!("close-{id}"), "symbol": symbol, "side": side,
        "qty": format!("{}", qty.abs()), "filled_qty": format!("{}", qty.abs()),
        "status": "filled", "type": "market", "order_class": "simple", "legs": Value::Null,
    });
    s.orders.push(o.clone());
    Json(o).into_response()
}

/// Fills of the market orders the mock filled, as `FILL` activities.
async fn activities(State(st): State<St>) -> Response {
    let s = st.lock();
    if s.down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    let at = now(&s);
    let v: Vec<Value> = s
        .orders
        .iter()
        .filter(|o| num(&o["filled_qty"]) > 0.0)
        .map(|o| {
            let price = s.prices.get(o["symbol"].as_str().unwrap_or("")).copied().unwrap_or(100.0);
            json!({
                "id": format!("fill-{}", o["id"].as_str().unwrap_or("")), "activity_type": "FILL",
                "type": if o["status"] == "partially_filled" { "partial_fill" } else { "fill" },
                "symbol": o["symbol"], "side": o["side"], "qty": o["filled_qty"],
                "price": format!("{price}"), "order_id": o["id"], "transaction_time": at,
            })
        })
        .collect();
    Json(v).into_response()
}

async fn watchlists(State(st): State<St>) -> Response {
    if st.lock().down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    Json(json!([{"id": "mock-list", "name": "Primary"}])).into_response()
}

async fn watchlist(State(st): State<St>, Path(id): Path<String>) -> Response {
    if st.lock().down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    if id != "mock-list" {
        return err(StatusCode::NOT_FOUND, "watchlist not found");
    }
    Json(json!({"id": id, "name": "Primary", "assets": [{"symbol": "AAPL"}, {"symbol": "MSFT"}]}))
        .into_response()
}

/// Two flat days of equity.
async fn portfolio_history(State(st): State<St>) -> Response {
    if st.lock().down {
        return err(StatusCode::SERVICE_UNAVAILABLE, "down");
    }
    Json(json!({
        "timestamp": [1_700_000_000_i64, 1_700_086_400_i64],
        "equity": [100000.0, 100000.0], "profit_loss": [0.0, 0.0],
    }))
    .into_response()
}

impl MockAlpaca {
    /// Starts the mocked API on a free local port.
    pub async fn start() -> std::io::Result<Self> {
        let state: St = Arc::default();
        let app = Router::new()
            .route("/v2/clock", get(clock))
            .route("/v2/orders", get(list).post(submit))
            .route("/v2/orders:by_client_order_id", get(by_cid))
            .route("/v2/orders/{id}", patch(replace).delete(cancel))
            .route("/v2/positions", get(positions))
            .route("/v2/positions/{symbol}", axum::routing::delete(close_position))
            .route("/v2/account", get(account))
            .route("/v2/account/activities", get(activities))
            .route("/v2/account/portfolio/history", get(portfolio_history))
            .route("/v2/assets/{symbol}", get(asset))
            .route("/v2/watchlists", get(watchlists))
            .route("/v2/watchlists/{id}", get(watchlist))
            .with_state(state.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", l.local_addr()?);
        tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        Ok(Self { url, state })
    }

    pub fn set_price(&self, symbol: &str, price: f64) {
        self.state.lock().prices.insert(symbol.to_uppercase(), price);
    }

    /// A position placed by hand (as if bought elsewhere), with no stop.
    pub fn put_position(&self, symbol: &str, qty: f64, price: f64) {
        self.state.lock().positions.insert(symbol.to_uppercase(), (qty, price));
    }

    /// Every order at the mock, flat with legs, as the path sees them.
    pub fn all_orders(&self) -> Vec<norsty_orders::BrokerOrder> {
        self.state.lock().orders.iter().map(crate::trading::order_of).collect()
    }
}
