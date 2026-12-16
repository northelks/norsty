//! The paper account as the feed reports it (`paper.account`, `paper.positions`,
//! `paper.orders`): Alpaca's objects, with the numbers it writes as strings read once here
//! into `Option<f64>`, so an honest zero and a missing value stay different (plan A5).
//! Fields the Terminal does not read are skipped.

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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_as_text_parse_once_and_zero_is_not_missing() {
        let account: PaperAccount = serde_json::from_value(json!({
            "account_number": "PA1", "status": "ACTIVE", "equity": "1000.50", "cash": "0",
            "buying_power": 12.5, "last_equity": null, "trading_blocked": false, "extra": 1,
        }))
        .unwrap();
        assert_eq!(account.equity, Some(1000.5));
        assert_eq!(account.cash, Some(0.0));
        assert_eq!(account.buying_power, Some(12.5));
        assert_eq!(account.last_equity, None);
        let order: PaperOrder =
            serde_json::from_value(json!({ "symbol": "AAPL", "stop_price": "not a number" }))
                .unwrap();
        assert_eq!(order.stop_price, None);
        assert_eq!(order.limit_price, None);
    }
}
