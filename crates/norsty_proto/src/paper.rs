//! The paper account as the feed reports it (`paper.account`, `paper.positions`,
//! `paper.orders`): Alpaca's objects, with the numbers it writes as strings read into
//! `Option<f64>`, so an honest zero and a missing value stay different. Fields the Terminal
//! does not read are skipped.

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// A number Alpaca writes as `"12.50"`, as a JSON number, or as null; a text that is no
/// number reads as missing.
fn numeric<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
    Ok(match Option::<Value>::deserialize(deserializer)? {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.trim().parse().ok(),
        Some(Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_)) | None => None,
    })
}

/// The paper account.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct PaperAccount {
    pub account_number: String,
    pub status: String,
    #[serde(deserialize_with = "numeric")]
    pub equity: Option<f64>,
    #[serde(deserialize_with = "numeric")]
    pub last_equity: Option<f64>,
    #[serde(deserialize_with = "numeric")]
    pub cash: Option<f64>,
    #[serde(deserialize_with = "numeric")]
    pub buying_power: Option<f64>,
    pub trading_blocked: bool,
}

/// A position of the paper account.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct PaperPosition {
    pub symbol: String,
    #[serde(deserialize_with = "numeric")]
    pub qty: Option<f64>,
    #[serde(deserialize_with = "numeric")]
    pub avg_entry_price: Option<f64>,
    #[serde(deserialize_with = "numeric")]
    pub current_price: Option<f64>,
    #[serde(deserialize_with = "numeric")]
    pub lastday_price: Option<f64>,
}

/// An order of the paper account; times are RFC 3339 as Alpaca writes them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct PaperOrder {
    pub id: String,
    pub client_order_id: String,
    pub symbol: String,
    /// buy or sell.
    pub side: String,
    /// market, limit, stop, stop_limit or trailing_stop.
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub order_class: Option<String>,
    pub status: Option<String>,
    pub time_in_force: Option<String>,
    #[serde(deserialize_with = "numeric")]
    pub qty: Option<f64>,
    #[serde(deserialize_with = "numeric")]
    pub filled_qty: Option<f64>,
    #[serde(deserialize_with = "numeric")]
    pub limit_price: Option<f64>,
    #[serde(deserialize_with = "numeric")]
    pub stop_price: Option<f64>,
    #[serde(deserialize_with = "numeric")]
    pub filled_avg_price: Option<f64>,
    pub created_at: Option<String>,
    pub filled_at: Option<String>,
    pub canceled_at: Option<String>,
}

/// `paper.status`: the user's switch of paper trading and the plan it is carrying out.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PaperStatus {
    /// The switch as stored, absent until the user first set it.
    pub switch: Option<Switch>,
    pub plan: Option<Plan>,
}

/// The user's switch: a strategy trades a paper account by itself while it is on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Switch {
    pub on: bool,
    /// The configured account (its venue must be paper).
    pub account: String,
    pub strategy: String,
    /// The strategy's group: this many stocks by dollar volume, chosen anew each month.
    pub group: usize,
    /// The dollars its weights are parts of; it does not grow with what it earns.
    pub capital: f64,
    /// Who set it and when.
    pub by: String,
    pub at_ms: i64,
}

/// A strategy's newest decision and the orders it led to on the account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Plan {
    pub strategy: String,
    pub settings: String,
    /// The bar time of the close it was decided at, epoch seconds.
    pub decided: i64,
    pub choices: Vec<crate::strategies::Choice>,
    pub orders: Vec<PlannedOrder>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlannedOrder {
    pub symbol: String,
    /// Shares, negative to sell.
    pub qty: f64,
    /// The close the plan counted with: what the fill is compared to.
    pub price: f64,
    /// The stop that goes to the broker with a purchase.
    pub stop: Option<f64>,
    pub state: OrderState,
}

/// What became of a planned order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum OrderState {
    /// Not sent yet; `tries` counts the broker's failures.
    Waiting {
        tries: u32,
    },
    /// The broker has it, under this id.
    Sent {
        id: String,
    },
    Refused {
        why: String,
    },
}
