//! Invariants checked from the journal and the broker after every drill and test: no two
//! orders for one intent, every position has a stop at the broker, no order after a halt.

use std::collections::HashMap;

use serde_json::Value;

use crate::broker::{BrokerOrder, Position};

/// The broken invariants, in words; empty when all hold.
pub fn check(
    journal: &[Value],
    broker_orders: &[BrokerOrder],
    positions: &[Position],
) -> Vec<String> {
    let mut out = Vec::new();
    // One order per intent: the broker never holds two orders with one client id, and one
    // intent key never got two client ids.
    let mut by_cid: HashMap<&str, usize> = HashMap::new();
    for o in broker_orders {
        *by_cid.entry(o.client_id.as_str()).or_default() += 1;
    }
    for (cid, n) in by_cid.iter().filter(|(c, n)| **n > 1 && !c.is_empty()) {
        out.push(format!("{n} orders at the broker with client id {cid}"));
    }
    let mut keys: HashMap<(String, String), std::collections::HashSet<String>> = HashMap::new();
    for e in journal.iter().filter(|e| e["kind"] == "intent") {
        let k = (
            e["strategy"].as_str().unwrap_or("").to_string(),
            e["key"].as_str().unwrap_or("").to_string(),
        );
        keys.entry(k).or_default().insert(e["client_id"].as_str().unwrap_or("").to_string());
    }
    for ((s, k), ids) in keys.iter().filter(|(_, v)| v.len() > 1) {
        out.push(format!("intent {s}/{k} has {} client ids", ids.len()));
    }
    // Every position has a stop at the broker.
    for p in positions.iter().filter(|p| p.qty != 0.0) {
        let has = broker_orders.iter().flat_map(|o| o.flat()).any(|o| {
            o.open()
                && o.symbol == p.symbol
                && (o.kind == "stop" || o.kind == "stop_limit" || o.kind == "trailing_stop")
        });
        if !has {
            out.push(format!("{} ({}) has no stop at the broker", p.symbol, p.qty));
        }
    }
    // No order sent while halted (a halt lasts until a resume); a protective stop is not an
    // order in that sense: it only shrinks the risk of what is held (7.6).
    let protect: std::collections::HashSet<&str> = journal
        .iter()
        .filter(|e| e["kind"] == "intent" && e["strategy"] == "protect")
        .filter_map(|e| e["client_id"].as_str())
        .collect();
    let mut halted = false;
    for e in journal {
        match e["kind"].as_str() {
            Some("halt") => halted = true,
            Some("resume") => halted = false,
            Some("sent" | "intent")
                if halted && e["client_id"].as_str().is_some_and(|c| protect.contains(c)) => {}
            Some("sent") if halted && e["recovered"] != true && e["after_error"].is_null() => {
                out.push(format!(
                    "order {} sent while halted",
                    e["client_id"].as_str().unwrap_or("?")
                ));
            }
            Some("intent") if halted => out.push(format!(
                "intent {} written while halted",
                e["client_id"].as_str().unwrap_or("?")
            )),
            _ => {}
        }
    }
    out
}
