//! The contract's checks every broker passes, no faults needed: the shapes, idempotent
//! client ids, refusing what the caps leave out, and the order path's invariants over the
//! broker (one order per intent, a stop at the broker, the halt, the restart, closing a
//! position, the trading history).

use std::path::Path;

use crate::contract::BrokerContract;
use norsty_orders::broker::{Broker, BrokerError, OrderRequest, OrderType, Side};
use norsty_orders::path::{Placed, Refusal, Venue};

use super::{Check, Subject, broken, intent, path};

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The caps, the account, the market clock and an asset answer in shape.
pub async fn shapes<S: Subject>(s: &S) -> Result<Check, String> {
    let b = s.broker();
    let caps = b.caps();
    let account = b.account().await.map_err(err)?;
    let clock = b.market_clock().await.map_err(err)?;
    let asset = b.asset("AAPL").await.map_err(err)?;
    let mut bad = Vec::new();
    if caps.name.is_empty() {
        bad.push("the caps have no name".to_string());
    }
    if !caps.order_types.contains(&OrderType::Market) {
        bad.push("market orders are not in the caps".into());
    }
    if !(account.equity > 0.0 && account.equity.is_finite()) {
        bad.push(format!("the account's equity is {}", account.equity));
    }
    if clock.now <= 0 || clock.next_open <= 0 || clock.next_close <= 0 {
        bad.push(format!("the market clock is empty: {clock:?}"));
    }
    if !asset.as_ref().is_some_and(|a| a.symbol == "AAPL" && a.tradable) {
        bad.push(format!("AAPL is not a tradable asset: {asset:?}"));
    }
    let notes = vec![format!(
        "{}: equity {:.2}, market {}, AAPL {}",
        caps.name,
        account.equity,
        if clock.is_open { "open" } else { "closed" },
        if asset.is_some() { "known" } else { "unknown" }
    )];
    Ok(Check::new(
        "shapes",
        "The caps, the account, the market clock and an asset answer in the contract's shape",
        bad.is_empty(),
        notes.into_iter().chain(bad).collect(),
        Vec::new(),
    ))
}

/// The same client id twice gives one order at the broker.
pub async fn client_id<S: Subject>(s: &S) -> Result<Check, String> {
    for (sym, px) in super::PRICES {
        s.set_price(sym, px);
    }
    let b = s.broker();
    let mut o = OrderRequest::market("conformance-cid-1", "AAPL", Side::Buy, 1.0);
    o.limit_price = Some(90.0);
    let first = b.submit(&o).await.map_err(err)?;
    let second = b.submit(&o).await;
    let same = second.as_ref().is_ok_and(|x| x.id == first.id);
    let found = b.by_client_id(&o.client_id).await.map_err(err)?;
    s.settle();
    let n = s.all_orders().iter().filter(|x| x.client_id == o.client_id).count();
    let notes = vec![format!(
        "the second send: {}; found by client id: {}; orders with it: {n}",
        match &second {
            Ok(_) if same => "the same order".to_string(),
            Ok(x) => format!("ANOTHER order {}", x.id),
            Err(e) => format!("refused ({e})"),
        },
        found.as_ref().is_some_and(|x| x.id == first.id)
    )];
    Ok(Check::new(
        "client id",
        "A repeated client id never makes a second order: the broker refuses it or answers the first",
        (second.is_err() || same) && n == 1 && found.is_some_and(|x| x.id == first.id),
        notes,
        Vec::new(),
    ))
}

/// An order type outside the caps is refused before it leaves, as unsupported.
pub async fn unsupported<S: Subject>(s: &S) -> Result<Check, String> {
    let b = s.broker();
    let caps = b.caps();
    let missing = [OrderType::StopLimit, OrderType::TrailingStop]
        .into_iter()
        .find(|t| !caps.order_types.contains(t));
    let Some(kind) = missing else {
        return Ok(Check::new(
            "unsupported",
            "An order the caps leave out is refused as unsupported",
            true,
            vec![format!("{} takes every order type", caps.name)],
            Vec::new(),
        ));
    };
    let mut o = OrderRequest::market("conformance-unsupported", "AAPL", Side::Buy, 1.0);
    match kind {
        OrderType::StopLimit => {
            o.stop_price = Some(105.0);
            o.limit_price = Some(106.0);
        }
        OrderType::Market | OrderType::Limit | OrderType::Stop | OrderType::TrailingStop => {
            o.trail_percent = Some(2.0);
        }
    }
    let r = b.submit(&o).await;
    let notes = vec![format!(
        "a {} order: {}",
        kind.name(),
        r.as_ref().err().map_or("sent?!".into(), ToString::to_string)
    )];
    Ok(Check::new(
        "unsupported",
        "An order the caps leave out is refused as unsupported",
        matches!(r, Err(BrokerError::Unsupported(_))),
        notes,
        Vec::new(),
    ))
}

/// The same intent twice: sent once, found the second time.
pub async fn one_order_per_intent<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    let p = path(s, dir, Venue::Emu)?;
    let first = p.place(&intent("once"), 0.0).await.map_err(err)?;
    let second = p.place(&intent("once"), 0.0).await.map_err(err)?;
    let notes = vec![format!(
        "first: {}; second: {}",
        if matches!(first, Placed::Sent(_)) { "sent" } else { "existing?!" },
        if matches!(second, Placed::Existing(_)) { "found, not sent" } else { "SENT AGAIN" }
    )];
    let b = broken(s, &p).await;
    Ok(Check::new(
        "one order per intent",
        "An intent placed twice is one order at the broker",
        matches!(first, Placed::Sent(_)) && matches!(second, Placed::Existing(_)),
        notes,
        b,
    ))
}

/// A filled entry leaves its position with a stop at the broker.
pub async fn stop_at_broker<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    let p = path(s, dir, Venue::Emu)?;
    p.place(&intent("stop"), 0.0).await.map_err(err)?;
    s.settle();
    let held = p
        .broker()
        .positions()
        .await
        .map_err(err)?
        .iter()
        .find(|x| x.symbol == "AAPL")
        .map_or(0.0, |x| x.qty);
    let notes = vec![format!("held {held} of 10")];
    let b = broken(s, &p).await;
    Ok(Check::new(
        "stop at the broker",
        "Every position the path opened has its stop at the broker",
        held > 0.0,
        notes,
        b,
    ))
}

/// A halt cancels the path's unfilled entries and refuses the next order.
pub async fn halt<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    let p = path(s, dir, Venue::Emu)?;
    let mut waiting = intent("halt-waiting");
    waiting.limit_price = Some(90.0);
    waiting.stop_loss = Some(85.0);
    waiting.take_profit = None;
    p.place(&waiting, 0.0).await.map_err(err)?;
    s.settle();
    let cancelled = p.halt("conformance").await.map_err(err)?;
    let next = p.place(&intent("halt-after"), 0.0).await;
    let open_entries = p
        .broker()
        .open_orders()
        .await
        .map_err(err)?
        .iter()
        .filter(|o| o.filled_qty == 0.0 && o.side_opens())
        .count();
    let notes = vec![
        format!("cancelled {}; open entries after: {open_entries}", cancelled.len()),
        format!(
            "an order after the halt: {}",
            next.as_ref().err().map_or("sent?!".into(), ToString::to_string)
        ),
    ];
    let b = broken(s, &p).await;
    Ok(Check::new(
        "halt",
        "A halt cancels the waiting entries and no order leaves until a resume",
        cancelled.len() == 1 && open_entries == 0 && matches!(next, Err(Refusal::Halted(..))),
        notes,
        b,
    ))
}

/// Sent and then the process died before it wrote "sent": the restart finds the order.
pub async fn restart<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    let p = path(s, dir, Venue::Emu)?;
    let it = intent("restart");
    let cid = norsty_orders::ids::client_id("conformance", &it.strategy, &it.key);
    p.journal()
        .write(
            "intent",
            0,
            serde_json::json!({"client_id": cid, "key": it.key, "strategy": it.strategy}),
        )
        .map_err(err)?;
    let mut req = OrderRequest::market(cid.clone(), "AAPL", Side::Buy, it.qty);
    req.stop_loss = it.stop_loss;
    req.take_profit = it.take_profit;
    p.broker().submit(&req).await.map_err(err)?;
    drop(p);
    let again = path(s, dir, Venue::Emu)?;
    let rec = again.reconcile().await.map_err(err)?;
    let existing = matches!(again.place(&it, 0.0).await, Ok(Placed::Existing(_)));
    s.settle();
    let n = s.all_orders().iter().filter(|o| o.client_id == cid).count();
    let notes = vec![format!(
        "recovered by client id: {}; the same intent again: {}; orders with its id: {n}",
        rec.recovered.len(),
        if existing { "found, not sent" } else { "SENT AGAIN" },
    )];
    let b = broken(s, &again).await;
    Ok(Check::new(
        "restart",
        "Killed between the send and its record, the restart finds the order by its client id",
        rec.recovered == vec![cid] && existing && n == 1,
        notes,
        b,
    ))
}

/// Closing a position cancels its exits and leaves nothing held.
pub async fn close_position<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    let p = path(s, dir, Venue::Emu)?;
    p.place(&intent("close"), 0.0).await.map_err(err)?;
    s.settle();
    let before = held(s).await?;
    let r = p.broker().close_position("AAPL").await;
    s.settle();
    let after = held(s).await?;
    let open = p
        .broker()
        .open_orders()
        .await
        .map_err(err)?
        .iter()
        .flat_map(|o| o.flat().into_iter().cloned().collect::<Vec<_>>())
        .filter(|o| o.symbol == "AAPL" && o.open() && o.side == Side::Sell && o.kind != "market")
        .count();
    let notes = vec![format!(
        "held {before} before, {after} after; the close: {}; open exits left: {open}",
        r.as_ref().map_or_else(ToString::to_string, |o| o.status.clone())
    )];
    let b = broken(s, &p).await;
    Ok(Check::new(
        "close position",
        "Closing a position cancels its stop and target and leaves nothing held",
        before > 0.0 && after == 0.0 && r.is_ok() && open == 0,
        notes,
        b,
    ))
}

async fn held<S: Subject>(s: &S) -> Result<f64, String> {
    Ok(s.broker()
        .positions()
        .await
        .map_err(err)?
        .iter()
        .find(|x| x.symbol == "AAPL")
        .map_or(0.0, |x| x.qty))
}

/// A fill shows in the trading history.
pub async fn activities<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    let p = path(s, dir, Venue::Emu)?;
    let placed = p.place(&intent("history"), 0.0).await.map_err(err)?;
    s.settle();
    let id = match &placed {
        Placed::Sent(o) | Placed::Existing(o) => o.id.clone(),
    };
    let acts = p.broker().activities(0).await.map_err(err)?;
    let fill =
        acts.iter().find(|a| a.order_id.as_deref() == Some(id.as_str()) && a.kind.contains("fill"));
    let notes = vec![format!(
        "{} activities; the entry's fill: {}",
        acts.len(),
        fill.map_or("missing".into(), |a| format!("{} at {}", a.qty, a.price))
    )];
    let b = broken(s, &p).await;
    Ok(Check::new(
        "activities",
        "A filled order shows in the trading history with its quantity and price",
        fill.is_some_and(|a| a.qty > 0.0 && a.price > 0.0 && a.symbol.as_deref() == Some("AAPL")),
        notes,
        b,
    ))
}
