//! Alpaca's Trading API as a [`Broker`]: `POST /v2/orders` (bracket and OTO with their
//! stop), `GET /v2/orders:by_client_order_id`, `GET /v2/orders?status=open&nested=true`,
//! `PATCH /v2/orders/{id}` (moving a stop), `DELETE /v2/orders/{id}`, `GET /v2/positions`,
//! `GET /v2/clock`; and the rest of the broker contract (`BrokerContract`: the account,
//! assets, closing a position, activities, watchlists, portfolio history). The base URL
//! picks the account: the mocked API in tests and drills, paper, or live; only the order
//! path with its guards holds one.

use secrecy::{ExposeSecret, SecretString};
use serde_json::{Value, json};

use crate::contract::{
    Account, Activity, Asset, AssetClass, BrokerCaps, BrokerContract, EquityPoint, MarketClock,
    Watchlist,
};
use norsty_orders::broker::{
    Broker, BrokerError, BrokerOrder, OrderClass, OrderRequest, OrderType, Position, Side,
    TimeInForce,
};

pub enum Auth {
    Keys {
        id: SecretString,
        secret: SecretString,
    },
    Bearer(SecretString),
    /// The mocked API.
    None,
}

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Keys { .. } => "Keys(..)",
            Self::Bearer(_) => "Bearer(..)",
            Self::None => "None",
        })
    }
}

pub struct AlpacaTrading {
    http: reqwest::Client,
    base: String,
    auth: Auth,
}

impl std::fmt::Debug for AlpacaTrading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AlpacaTrading").field("base", &self.base).finish_non_exhaustive()
    }
}

fn num(v: &Value) -> f64 {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0)
}

fn opt(v: &Value) -> Option<f64> {
    (!v.is_null()).then(|| num(v))
}

fn money(x: f64) -> String {
    format!("{:.2}", (x * 100.0).round() / 100.0)
}

/// An order from Alpaca's JSON.
pub fn order_of(v: &Value) -> BrokerOrder {
    BrokerOrder {
        id: v["id"].as_str().unwrap_or("").into(),
        client_id: v["client_order_id"].as_str().unwrap_or("").into(),
        symbol: v["symbol"].as_str().unwrap_or("").into(),
        side: if v["side"] == "sell" { Side::Sell } else { Side::Buy },
        qty: num(&v["qty"]),
        filled_qty: num(&v["filled_qty"]),
        filled_avg_price: opt(&v["filled_avg_price"]),
        status: v["status"].as_str().unwrap_or("").into(),
        kind: v["type"].as_str().or_else(|| v["order_type"].as_str()).unwrap_or("").into(),
        stop_price: opt(&v["stop_price"]),
        class: v["order_class"].as_str().filter(|s| !s.is_empty()).unwrap_or("simple").into(),
        legs: v["legs"].as_array().map(|l| l.iter().map(order_of).collect()).unwrap_or_default(),
    }
}

/// The body of `POST /v2/orders` for a request.
pub fn body_of(o: &OrderRequest) -> Value {
    let mut b = json!({
        "symbol": o.symbol,
        "qty": format!("{}", o.qty),
        "side": if o.side == Side::Buy { "buy" } else { "sell" },
        "client_order_id": o.client_id,
        "type": o.order_type().name(),
        "time_in_force": o.time_in_force().name(),
    });
    if let Some(l) = o.limit_price {
        b["limit_price"] = json!(money(l));
    }
    if let Some(s) = o.stop_price {
        b["stop_price"] = json!(money(s));
    }
    if let Some(p) = o.trail_percent {
        b["trail_percent"] = json!(format!("{p}"));
    }
    let class = o.order_class();
    if class != OrderClass::Simple {
        b["order_class"] = json!(class.name());
    }
    if let Some(s) = o.stop_loss {
        b["stop_loss"] = json!({"stop_price": money(s)});
    }
    if let Some(t) = o.take_profit {
        b["take_profit"] = json!({"limit_price": money(t)});
    }
    // An OCO pair is a limit order at the target with the stop beside it.
    if class == OrderClass::Oco {
        b["type"] = json!("limit");
    }
    b
}

/// Epoch milliseconds from an RFC 3339 time, as Alpaca writes them.
fn millis(v: &Value) -> Result<i64, BrokerError> {
    let t = v.as_str().ok_or_else(|| BrokerError::Shape(format!("not a time: {v}")))?;
    t.parse::<jiff::Timestamp>()
        .map(|t| t.as_millisecond())
        .map_err(|e| BrokerError::Shape(format!("{t}: {e}")))
}

fn rfc3339(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).unwrap_or(jiff::Timestamp::UNIX_EPOCH).to_string()
}

/// A fill has its moment; a non-trade event only its New York day.
fn activity_time(a: &Value) -> i64 {
    millis(&a["transaction_time"]).unwrap_or_else(|_| {
        a["date"]
            .as_str()
            .and_then(|d| d.parse::<jiff::civil::Date>().ok())
            .map_or(0, |d| norsty_core::time::ny_at(d, 0, 0) * 1000)
    })
}

fn side_of(v: &Value) -> Option<Side> {
    match v.as_str() {
        Some("buy") => Some(Side::Buy),
        Some("sell" | "sell_short") => Some(Side::Sell),
        _ => None,
    }
}

impl AlpacaTrading {
    pub fn new(base: &str, auth: Auth) -> Self {
        Self {
            http: {
                norsty_core::tls();
                reqwest::Client::builder()
            }
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .expect("http client"),
            base: base.trim_end_matches('/').into(),
            auth,
        }
    }

    fn req(&self, m: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let r = self.http.request(m, format!("{}{path}", self.base));
        match &self.auth {
            Auth::Keys { id, secret } => r
                .header("APCA-API-KEY-ID", id.expose_secret())
                .header("APCA-API-SECRET-KEY", secret.expose_secret()),
            Auth::Bearer(t) => r.bearer_auth(t.expose_secret()),
            Auth::None => r,
        }
    }

    async fn send(&self, rb: reqwest::RequestBuilder) -> Result<(u16, Value), BrokerError> {
        let r = rb.send().await.map_err(|e| BrokerError::Network(e.to_string()))?;
        let status = r.status().as_u16();
        let text = r.text().await.map_err(|e| BrokerError::Network(e.to_string()))?;
        let v = if text.trim().is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        Ok((status, v))
    }

    /// The account's P&L today (`equity - last_equity` of `GET /v2/account`), for the
    /// daily loss limit.
    pub async fn day_pnl(&self) -> Result<f64, BrokerError> {
        Ok(self.account().await?.day_pnl())
    }

    /// Sends and fails on an error status.
    async fn call(&self, rb: reqwest::RequestBuilder) -> Result<Value, BrokerError> {
        let (s, v) = self.send(rb).await?;
        if s >= 400 {
            return Err(Self::fail(s, &v));
        }
        Ok(v)
    }

    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.req(reqwest::Method::GET, path)
    }

    fn fail(status: u16, v: &Value) -> BrokerError {
        BrokerError::Http {
            status,
            message: v["message"].as_str().map_or_else(|| v.to_string(), String::from),
        }
    }
}

impl Broker for AlpacaTrading {
    async fn clock(&self) -> Result<i64, BrokerError> {
        let (s, v) = self.send(self.req(reqwest::Method::GET, "/v2/clock")).await?;
        if s >= 400 {
            return Err(Self::fail(s, &v));
        }
        let t = v["timestamp"].as_str().ok_or_else(|| BrokerError::Shape("no timestamp".into()))?;
        t.parse::<jiff::Timestamp>()
            .map(|t| t.as_millisecond())
            .map_err(|e| BrokerError::Shape(e.to_string()))
    }

    async fn submit(&self, o: &OrderRequest) -> Result<BrokerOrder, BrokerError> {
        let (s, v) =
            self.send(self.req(reqwest::Method::POST, "/v2/orders").json(&body_of(o))).await?;
        if s >= 400 {
            return Err(Self::fail(s, &v));
        }
        Ok(order_of(&v))
    }

    async fn by_client_id(&self, client_id: &str) -> Result<Option<BrokerOrder>, BrokerError> {
        let (s, v) = self
            .send(
                self.req(reqwest::Method::GET, "/v2/orders:by_client_order_id")
                    .query(&[("client_order_id", client_id), ("nested", "true")]),
            )
            .await?;
        match s {
            404 => Ok(None),
            s if s >= 400 => Err(Self::fail(s, &v)),
            _ => Ok(Some(order_of(&v))),
        }
    }

    async fn open_orders(&self) -> Result<Vec<BrokerOrder>, BrokerError> {
        let (s, v) = self
            .send(self.req(reqwest::Method::GET, "/v2/orders").query(&[
                ("status", "open"),
                ("nested", "true"),
                ("limit", "500"),
            ]))
            .await?;
        if s >= 400 {
            return Err(Self::fail(s, &v));
        }
        Ok(v.as_array().map(|a| a.iter().map(order_of).collect()).unwrap_or_default())
    }

    async fn positions(&self) -> Result<Vec<Position>, BrokerError> {
        let (s, v) = self.send(self.req(reqwest::Method::GET, "/v2/positions")).await?;
        if s >= 400 {
            return Err(Self::fail(s, &v));
        }
        Ok(v.as_array()
            .map(|a| {
                a.iter()
                    .map(|p| Position {
                        symbol: p["symbol"].as_str().unwrap_or("").into(),
                        qty: num(&p["qty"]),
                        avg_price: num(&p["avg_entry_price"]),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn replace_stop(&self, order_id: &str, stop: f64) -> Result<BrokerOrder, BrokerError> {
        let (s, v) = self
            .send(
                self.req(reqwest::Method::PATCH, &format!("/v2/orders/{order_id}"))
                    .json(&json!({"stop_price": money(stop)})),
            )
            .await?;
        if s >= 400 {
            return Err(Self::fail(s, &v));
        }
        Ok(order_of(&v))
    }

    async fn cancel(&self, order_id: &str) -> Result<(), BrokerError> {
        let (s, v) =
            self.send(self.req(reqwest::Method::DELETE, &format!("/v2/orders/{order_id}"))).await?;
        // 404: gone; 422: no longer cancelable (filled, or cancelled with its OCO pair).
        if s >= 400 && s != 404 && s != 422 {
            return Err(Self::fail(s, &v));
        }
        Ok(())
    }
}

impl BrokerContract for AlpacaTrading {
    fn caps(&self) -> BrokerCaps {
        use OrderType::{Limit, Market, Stop, StopLimit, TrailingStop};
        use TimeInForce::{Cls, Day, Fok, Gtc, Ioc, Opg};
        BrokerCaps {
            name: "alpaca".into(),
            paper: self.base.contains("paper"),
            fractional: true,
            short: true,
            extended_hours: true,
            order_types: vec![Market, Limit, Stop, StopLimit, TrailingStop],
            order_classes: vec![
                OrderClass::Simple,
                OrderClass::Bracket,
                OrderClass::Oco,
                OrderClass::Oto,
            ],
            time_in_force: vec![Day, Gtc, Opg, Cls, Ioc, Fok],
            watchlists: true,
            portfolio_history: true,
        }
    }

    async fn account(&self) -> Result<Account, BrokerError> {
        let v = self.call(self.get("/v2/account")).await?;
        Ok(Account {
            id: v["id"].as_str().unwrap_or("").into(),
            status: v["status"].as_str().unwrap_or("").to_lowercase(),
            currency: v["currency"].as_str().unwrap_or("USD").into(),
            cash: num(&v["cash"]),
            equity: num(&v["equity"]),
            last_equity: num(&v["last_equity"]),
            buying_power: num(&v["buying_power"]),
            day_trades: num(&v["daytrade_count"]) as u32,
            pattern_day_trader: v["pattern_day_trader"] == true,
            trading_blocked: v["trading_blocked"] == true || v["account_blocked"] == true,
        })
    }

    async fn market_clock(&self) -> Result<MarketClock, BrokerError> {
        let v = self.call(self.get("/v2/clock")).await?;
        Ok(MarketClock {
            now: millis(&v["timestamp"])?,
            is_open: v["is_open"] == true,
            next_open: millis(&v["next_open"])?,
            next_close: millis(&v["next_close"])?,
        })
    }

    async fn asset(&self, symbol: &str) -> Result<Option<Asset>, BrokerError> {
        let (s, v) = self.send(self.get(&format!("/v2/assets/{symbol}"))).await?;
        match s {
            404 => return Ok(None),
            s if s >= 400 => return Err(Self::fail(s, &v)),
            _ => {}
        }
        // Only US stocks are traded here: anything else is a symbol this account does not know.
        if v["class"].as_str().is_some_and(|class| class != "us_equity") {
            return Ok(None);
        }
        Ok(Some(Asset {
            symbol: v["symbol"].as_str().unwrap_or(symbol).into(),
            class: AssetClass::UsEquity,
            exchange: v["exchange"].as_str().unwrap_or("").into(),
            tradable: v["tradable"] == true,
            fractionable: v["fractionable"] == true,
            shortable: v["shortable"] == true,
            easy_to_borrow: v["easy_to_borrow"] == true,
        }))
    }

    async fn close_position(&self, symbol: &str) -> Result<BrokerOrder, BrokerError> {
        let v = self
            .call(
                self.req(reqwest::Method::DELETE, &format!("/v2/positions/{symbol}"))
                    .query(&[("cancel_orders", "true")]),
            )
            .await?;
        Ok(order_of(&v))
    }

    async fn activities(&self, after: i64) -> Result<Vec<Activity>, BrokerError> {
        let v = self
            .call(self.get("/v2/account/activities").query(&[
                ("after", rfc3339(after).as_str()),
                ("direction", "asc"),
                ("page_size", "100"),
            ]))
            .await?;
        let items = v.as_array().cloned().unwrap_or_default();
        Ok(items
            .iter()
            .map(|a| {
                let fill = a["activity_type"] == "FILL";
                Activity {
                    id: a["id"].as_str().unwrap_or("").into(),
                    kind: if fill {
                        a["type"].as_str().unwrap_or("fill").into()
                    } else {
                        a["activity_type"].as_str().unwrap_or("").to_lowercase()
                    },
                    symbol: a["symbol"].as_str().map(String::from),
                    side: side_of(&a["side"]),
                    qty: num(&a["qty"]),
                    price: num(&a["price"]),
                    amount: num(&a["net_amount"]),
                    order_id: a["order_id"].as_str().map(String::from),
                    at: activity_time(a),
                }
            })
            .collect())
    }

    async fn watchlists(&self) -> Result<Vec<Watchlist>, BrokerError> {
        let v = self.call(self.get("/v2/watchlists")).await?;
        let mut out = Vec::new();
        for w in v.as_array().cloned().unwrap_or_default() {
            let id = w["id"].as_str().unwrap_or("").to_string();
            // The list leaves the assets out; each watchlist brings its own.
            let full = self.call(self.get(&format!("/v2/watchlists/{id}"))).await?;
            out.push(Watchlist {
                name: w["name"].as_str().unwrap_or("").into(),
                symbols: full["assets"]
                    .as_array()
                    .map(|a| {
                        a.iter().filter_map(|x| x["symbol"].as_str().map(String::from)).collect()
                    })
                    .unwrap_or_default(),
                id,
            });
        }
        Ok(out)
    }

    async fn portfolio_history(&self, from: i64, to: i64) -> Result<Vec<EquityPoint>, BrokerError> {
        let v = self
            .call(self.get("/v2/account/portfolio/history").query(&[
                ("timeframe", "1D"),
                ("start", rfc3339(from * 1000).as_str()),
                ("end", rfc3339(to * 1000).as_str()),
            ]))
            .await?;
        let at = |k: &str, i: usize| v[k].get(i).map(num).unwrap_or(0.0);
        let n = v["timestamp"].as_array().map_or(0, Vec::len);
        Ok((0..n)
            .map(|i| EquityPoint {
                t: v["timestamp"][i].as_i64().unwrap_or(0),
                equity: at("equity", i),
                profit_loss: at("profit_loss", i),
            })
            .collect())
    }
}
