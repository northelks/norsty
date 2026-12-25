//! Alpaca's Trading API as the order path's [`Broker`], and the account behind it. The base
//! URL picks the account; only the order path with its guards sends an order.

use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};

use crate::orders::broker::{Broker, BrokerOrder, OrderKind, OrderRequest, Position, Side};
use crate::{BrokerError, Http};

/// The account as the broker reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub number: String,
    pub status: String,
    pub currency: String,
    pub equity: f64,
    /// The equity at the close of the day before.
    pub last_equity: f64,
}

#[derive(Debug, Clone)]
pub struct Trading {
    http: Http,
    base: String,
}

/// Alpaca writes its numbers as strings.
fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok())
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// A number the order path decides by: a missing one is an error, never a zero.
fn needed(v: &Value, name: &str) -> Result<f64, BrokerError> {
    number(&v[name]).ok_or_else(|| BrokerError::Shape(format!("no {name}")))
}

fn price(x: f64) -> String {
    format!("{x:.2}")
}

/// An order from Alpaca's JSON.
fn order_of(v: &Value) -> Result<BrokerOrder, BrokerError> {
    let id = v["id"].as_str().ok_or_else(|| BrokerError::Shape("an order without an id".into()))?;
    let legs = v["legs"].as_array().map(Vec::as_slice).unwrap_or_default();
    Ok(BrokerOrder {
        id: id.to_owned(),
        client_id: text(&v["client_order_id"]),
        symbol: text(&v["symbol"]),
        side: if v["side"] == "sell" { Side::Sell } else { Side::Buy },
        qty: number(&v["qty"]).unwrap_or(0.0),
        filled_qty: number(&v["filled_qty"]).unwrap_or(0.0),
        filled_avg_price: number(&v["filled_avg_price"]),
        status: text(&v["status"]),
        kind: text(&v["type"]),
        stop_price: number(&v["stop_price"]),
        legs: legs.iter().map(order_of).collect::<Result<_, _>>()?,
    })
}

/// The body of `POST /v2/orders` for a request.
fn body_of(o: &OrderRequest) -> Value {
    let mut body = json!({
        "symbol": o.symbol,
        "qty": o.qty.to_string(),
        "side": match o.side { Side::Buy => "buy", Side::Sell => "sell" },
        "client_order_id": o.client_id,
        "type": o.kind.name(),
        // A stop outlives the day, so does the order that brings one.
        "time_in_force": "gtc",
    });
    match o.kind {
        OrderKind::Market { stop_loss: None } => body["time_in_force"] = json!("day"),
        OrderKind::Market { stop_loss: Some(stop) } => {
            body["order_class"] = json!("oto");
            body["stop_loss"] = json!({ "stop_price": price(stop) });
        }
        OrderKind::Stop { price: stop } => body["stop_price"] = json!(price(stop)),
    }
    body
}

fn list(v: &Value) -> Result<&Vec<Value>, BrokerError> {
    v.as_array().ok_or_else(|| BrokerError::Shape("not a list".into()))
}

impl Trading {
    pub fn new(base: &str, key: &str, secret: &str) -> Result<Self, BrokerError> {
        let http = Http::new(key, secret, Duration::from_secs(15))?;
        Ok(Self { http, base: base.trim_end_matches('/').to_owned() })
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, BrokerError> {
        self.http.get(&format!("{}{path}", self.base), query).await
    }

    pub async fn account(&self) -> Result<Account, BrokerError> {
        let v = self.get("/v2/account", &[]).await?;
        Ok(Account {
            number: text(&v["account_number"]),
            status: text(&v["status"]),
            currency: text(&v["currency"]),
            equity: needed(&v, "equity")?,
            last_equity: needed(&v, "last_equity")?,
        })
    }

    /// Today's profit or loss, for the daily loss limit.
    pub async fn day_pnl(&self) -> Result<f64, BrokerError> {
        let account = self.account().await?;
        Ok(account.equity - account.last_equity)
    }

    pub async fn market_open(&self) -> Result<bool, BrokerError> {
        let clock = self.get("/v2/clock", &[]).await?;
        clock["is_open"].as_bool().ok_or_else(|| BrokerError::Shape("no is_open".into()))
    }
}

impl Broker for Trading {
    async fn submit(&self, o: &OrderRequest) -> Result<BrokerOrder, BrokerError> {
        let request = self.http.request(Method::POST, &format!("{}/v2/orders", self.base));
        order_of(&self.http.json(request.json(&body_of(o))).await?)
    }

    async fn by_client_id(&self, client_id: &str) -> Result<Option<BrokerOrder>, BrokerError> {
        let query = [("client_order_id", client_id), ("nested", "true")];
        match self.get("/v2/orders:by_client_order_id", &query).await {
            Ok(v) => order_of(&v).map(Some),
            Err(BrokerError::Http { status: 404, message: _ }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    async fn open_orders(&self) -> Result<Vec<BrokerOrder>, BrokerError> {
        let query = [("status", "open"), ("nested", "true"), ("limit", "500")];
        list(&self.get("/v2/orders", &query).await?)?.iter().map(order_of).collect()
    }

    async fn positions(&self) -> Result<Vec<Position>, BrokerError> {
        list(&self.get("/v2/positions", &[]).await?)?
            .iter()
            .map(|p| {
                let paid = needed(p, "avg_entry_price")?;
                Ok(Position {
                    symbol: text(&p["symbol"]),
                    qty: needed(p, "qty")?,
                    avg_price: paid,
                    price: number(&p["current_price"]).unwrap_or(paid),
                })
            })
            .collect()
    }

    async fn cancel(&self, order_id: &str) -> Result<(), BrokerError> {
        let url = format!("{}/v2/orders/{order_id}", self.base);
        match self.http.json(self.http.request(Method::DELETE, &url)).await {
            // 404: gone; 422: no longer cancelable (filled, or cancelled with its parent).
            Ok(_) | Err(BrokerError::Http { status: 404 | 422, message: _ }) => Ok(()),
            Err(e) => Err(e),
        }
    }
}
