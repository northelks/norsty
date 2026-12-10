//! The demo's broker (stage D4): an account in memory behind the real order path, so the
//! autonomous mode trades the demo exactly as it would trade paper. A market order fills at
//! the played price, a cent of slippage against it; a stop waits at the broker and fills
//! when the played price reaches it. Its state reads out in Alpaca's shapes, which the
//! Terminal already shows. Nothing leaves the process.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use norsty_orders::broker::{
    Broker, BrokerError, BrokerOrder, OrderRequest, OrderType, Position, Side,
};
use serde_json::{Value, json};

/// What one order did and when (epoch seconds), for the order list.
#[derive(Debug, Clone)]
struct Kept {
    order: BrokerOrder,
    created: i64,
    filled: Option<i64>,
    canceled: Option<i64>,
    /// The price of a limit order (only the carried positions' targets have one).
    limit: Option<f64>,
}

/// A position the demo account holds from before the played day.
#[derive(Debug, Clone)]
pub struct Carried {
    pub symbol: String,
    /// Shares, negative for a short.
    pub qty: f64,
    pub entry: f64,
    pub stop: f64,
    pub target: f64,
    /// The price at the start of the played day.
    pub price: f64,
}

#[derive(Debug, Default)]
struct Book {
    cash: f64,
    /// Symbol → (shares, average price).
    held: BTreeMap<String, (f64, f64)>,
    orders: Vec<Kept>,
    prices: BTreeMap<String, f64>,
    next: u64,
}

#[derive(Debug)]
pub struct DemoBroker {
    book: Mutex<Book>,
    start_cash: f64,
    /// The played time, epoch milliseconds.
    now_ms: AtomicI64,
}

fn shut<'a>(m: &'a Mutex<Book>) -> std::sync::MutexGuard<'a, Book> {
    // A poisoned book is a panic elsewhere in this process; its numbers are still whole.
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn iso(t: i64) -> Value {
    jiff::Timestamp::from_second(t).map_or(Value::Null, |x| json!(x.to_string()))
}

impl DemoBroker {
    pub fn new(cash: f64) -> Self {
        Self {
            book: Mutex::new(Book { cash, ..Book::default() }),
            start_cash: cash,
            now_ms: AtomicI64::new(0),
        }
    }

    /// An account that comes into the played day holding `carried` from earlier days, each
    /// under its own stop at the broker, so the book shows positions in profit and in loss
    /// from the first moment. The day's profit and loss counts from the opening prices.
    pub fn with_carried(cash: f64, carried: &[Carried], opened_at: i64) -> Self {
        let broker = Self::new(cash);
        let mut start_cash = cash;
        {
            let mut book = shut(&broker.book);
            for c in carried {
                book.cash -= c.qty * c.entry;
                start_cash += c.qty * (c.price - c.entry);
                book.held.insert(c.symbol.clone(), (c.qty, c.entry));
                book.prices.insert(c.symbol.clone(), c.price);
                let entry_id = Self::id(&mut book);
                let stop_id = Self::id(&mut book);
                let order = |id: String, side: Side, kind: &str| BrokerOrder {
                    id,
                    client_id: format!("carried-{}-{kind}", c.symbol.to_lowercase()),
                    symbol: c.symbol.clone(),
                    side,
                    qty: c.qty.abs(),
                    filled_qty: 0.0,
                    filled_avg_price: None,
                    status: "new".into(),
                    kind: kind.into(),
                    stop_price: None,
                    class: "simple".into(),
                    legs: Vec::new(),
                };
                let (open_side, close_side) =
                    if c.qty > 0.0 { (Side::Buy, Side::Sell) } else { (Side::Sell, Side::Buy) };
                let mut entry = order(entry_id, open_side, "market");
                entry.status = "filled".into();
                entry.filled_qty = c.qty.abs();
                entry.filled_avg_price = Some(c.entry);
                book.orders.push(Kept {
                    order: entry,
                    created: opened_at,
                    filled: Some(opened_at),
                    canceled: None,
                    limit: None,
                });
                let mut stop = order(stop_id, close_side, "stop");
                stop.stop_price = Some(c.stop);
                book.orders.push(Kept {
                    order: stop,
                    created: opened_at,
                    filled: None,
                    canceled: None,
                    limit: None,
                });
                let target_id = Self::id(&mut book);
                book.orders.push(Kept {
                    order: order(target_id, close_side, "limit"),
                    created: opened_at,
                    filled: None,
                    canceled: None,
                    limit: Some(c.target),
                });
            }
        }
        Self { book: broker.book, start_cash, now_ms: broker.now_ms }
    }

    /// The played moment and its prices; fills the stops the prices reached.
    pub fn tick(&self, now_ms: i64, prices: &BTreeMap<String, f64>) {
        self.now_ms.store(now_ms, Ordering::Relaxed);
        let mut book = shut(&self.book);
        book.prices.extend(prices.iter().map(|(s, p)| (s.clone(), *p)));
        let now = now_ms / 1000;
        let due: Vec<(usize, Option<usize>)> = book
            .orders
            .iter()
            .enumerate()
            .flat_map(|(i, k)| {
                let parent = (k.order.open() && k.order.kind == "stop").then_some((i, None));
                let legs = k
                    .order
                    .legs
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.open() && l.kind == "stop")
                    .map(move |(j, _)| (i, Some(j)));
                parent.into_iter().chain(legs)
            })
            .collect();
        for (i, leg) in due {
            let order = match leg {
                Some(j) => book.orders[i].order.legs[j].clone(),
                None => book.orders[i].order.clone(),
            };
            let (Some(stop), Some(px)) =
                (order.stop_price, book.prices.get(&order.symbol).copied())
            else {
                continue;
            };
            let hit = match order.side {
                Side::Sell => px <= stop,
                Side::Buy => px >= stop,
            };
            if hit {
                let fill = Self::fill(&mut book, &order.symbol, order.side, order.qty, px);
                let target = match leg {
                    Some(j) => &mut book.orders[i].order.legs[j],
                    None => &mut book.orders[i].order,
                };
                target.status = "filled".into();
                target.filled_qty = order.qty;
                target.filled_avg_price = Some(fill);
                if leg.is_none() {
                    book.orders[i].filled = Some(now);
                }
            }
        }
        // The carried positions' targets fill at their limit when the price reaches it.
        for i in 0..book.orders.len() {
            let kept = &book.orders[i];
            let (Some(limit), Some(px)) =
                (kept.limit, book.prices.get(&kept.order.symbol).copied())
            else {
                continue;
            };
            let reached = match kept.order.side {
                Side::Sell => px >= limit,
                Side::Buy => px <= limit,
            };
            if !kept.order.open() || !reached {
                continue;
            }
            let (symbol, side, qty) = (kept.order.symbol.clone(), kept.order.side, kept.order.qty);
            let fill = Self::fill(&mut book, &symbol, side, qty, px);
            let kept = &mut book.orders[i];
            kept.order.status = "filled".into();
            kept.order.filled_qty = qty;
            kept.order.filled_avg_price = Some(fill);
            kept.filled = Some(now);
        }
        // A carried position closed by its stop or its target: the other order goes.
        let Book { cash: _, held, orders, prices: _, next: _ } = &mut *book;
        for kept in orders.iter_mut().filter(|k| {
            k.order.open()
                && k.order.client_id.starts_with("carried-")
                && !held.contains_key(&k.order.symbol)
        }) {
            kept.order.status = "canceled".into();
            kept.canceled = Some(now);
        }
    }

    /// Moves the cash and the position; the price paid, a cent against the order.
    fn fill(book: &mut Book, symbol: &str, side: Side, qty: f64, px: f64) -> f64 {
        let paid = match side {
            Side::Buy => px + 0.01,
            Side::Sell => (px - 0.01).max(0.01),
        };
        let signed = match side {
            Side::Buy => qty,
            Side::Sell => -qty,
        };
        book.cash -= signed * paid;
        let (shares, avg) = book.held.get(symbol).copied().unwrap_or((0.0, 0.0));
        let after = shares + signed;
        if after.abs() < 1e-9 {
            book.held.remove(symbol);
        } else if shares.abs() < 1e-9 || shares.signum() != after.signum() {
            book.held.insert(symbol.to_owned(), (after, paid));
        } else if after.abs() > shares.abs() {
            book.held.insert(symbol.to_owned(), (after, (shares * avg + signed * paid) / after));
        } else {
            book.held.insert(symbol.to_owned(), (after, avg));
        }
        paid
    }

    fn equity(book: &Book) -> f64 {
        book.cash
            + book
                .held
                .iter()
                .map(|(s, (q, avg))| q * book.prices.get(s).copied().unwrap_or(*avg))
                .sum::<f64>()
    }

    /// The day's profit or loss so far against the starting cash.
    pub fn day_pnl(&self) -> f64 {
        Self::equity(&shut(&self.book)) - self.start_cash
    }

    /// The account, its positions and its orders as Alpaca reports them.
    pub fn report(&self) -> (Value, Value, Value) {
        let book = shut(&self.book);
        let equity = Self::equity(&book);
        let account = json!({
            "account_number": "DEMO", "status": "ACTIVE", "trading_blocked": false,
            "equity": format!("{equity:.2}"), "last_equity": format!("{:.2}", self.start_cash),
            "cash": format!("{:.2}", book.cash), "buying_power": format!("{:.2}", book.cash.max(0.0)),
        });
        let positions: Vec<Value> = book
            .held
            .iter()
            .map(|(s, (q, avg))| {
                json!({
                    "symbol": s, "qty": q.to_string(), "avg_entry_price": format!("{avg:.2}"),
                    "current_price": format!("{:.2}", book.prices.get(s).copied().unwrap_or(*avg)),
                })
            })
            .collect();
        let one = |o: &BrokerOrder, k: &Kept| {
            json!({
                "id": o.id, "client_order_id": o.client_id, "symbol": o.symbol,
                "side": match o.side { Side::Buy => "buy", Side::Sell => "sell" },
                "qty": o.qty.to_string(), "filled_qty": o.filled_qty.to_string(),
                "filled_avg_price": o.filled_avg_price.map(|p| format!("{p:.2}")),
                "type": o.kind, "status": o.status, "order_class": o.class,
                "stop_price": o.stop_price.map(|p| format!("{p:.2}")), "limit_price": k.limit.map(|p| format!("{p:.2}")),
                "time_in_force": if o.kind == "stop" { "gtc" } else { "day" },
                "created_at": iso(k.created),
                "filled_at": if o.status == "filled" { iso(k.filled.unwrap_or(k.created)) } else { Value::Null },
                "canceled_at": k.canceled.map_or(Value::Null, iso),
            })
        };
        let orders: Vec<Value> = book
            .orders
            .iter()
            .rev()
            .flat_map(|k| {
                std::iter::once(one(&k.order, k))
                    .chain(k.order.legs.iter().map(|l| one(l, k)))
                    .collect::<Vec<_>>()
            })
            .collect();
        (account, json!(positions), json!(orders))
    }

    fn id(book: &mut Book) -> String {
        book.next += 1;
        format!("demo-{:06}", book.next)
    }

    fn find<'a>(book: &'a mut Book, id: &str) -> Option<&'a mut BrokerOrder> {
        book.orders
            .iter_mut()
            .flat_map(|k| std::iter::once(&mut k.order))
            .find_map(|o| if o.id == id { Some(o) } else { o.legs.iter_mut().find(|l| l.id == id) })
    }
}

impl Broker for DemoBroker {
    async fn clock(&self) -> Result<i64, BrokerError> {
        Ok(self.now_ms.load(Ordering::Relaxed))
    }

    async fn submit(&self, o: &OrderRequest) -> Result<BrokerOrder, BrokerError> {
        let mut book = shut(&self.book);
        let now = self.now_ms.load(Ordering::Relaxed) / 1000;
        let id = Self::id(&mut book);
        let kind = o.order_type();
        let mut order = BrokerOrder {
            id,
            client_id: o.client_id.clone(),
            symbol: o.symbol.clone(),
            side: o.side,
            qty: o.qty,
            filled_qty: 0.0,
            filled_avg_price: None,
            status: "new".into(),
            kind: kind.name().into(),
            stop_price: o.stop_price,
            class: o.order_class().name().into(),
            legs: Vec::new(),
        };
        let mut filled = None;
        match kind {
            OrderType::Market => {
                let px = book
                    .prices
                    .get(&o.symbol)
                    .copied()
                    .ok_or_else(|| BrokerError::Shape(format!("no price for {}", o.symbol)))?;
                order.filled_avg_price = Some(Self::fill(&mut book, &o.symbol, o.side, o.qty, px));
                order.filled_qty = o.qty;
                order.status = "filled".into();
                filled = Some(now);
            }
            OrderType::Stop => {}
            OrderType::Limit | OrderType::StopLimit | OrderType::TrailingStop => {
                return Err(BrokerError::Unsupported(format!(
                    "{} orders in the demo",
                    kind.name()
                )));
            }
        }
        if let Some(stop) = o.stop_loss {
            let leg_id = Self::id(&mut book);
            order.legs.push(BrokerOrder {
                id: leg_id,
                client_id: format!("{}-stop", o.client_id),
                symbol: o.symbol.clone(),
                side: o.side.other(),
                qty: o.qty,
                filled_qty: 0.0,
                filled_avg_price: None,
                status: "new".into(),
                kind: "stop".into(),
                stop_price: Some(stop),
                class: order.class.clone(),
                legs: Vec::new(),
            });
        }
        book.orders.push(Kept {
            order: order.clone(),
            created: now,
            filled,
            canceled: None,
            limit: None,
        });
        Ok(order)
    }

    async fn by_client_id(&self, client_id: &str) -> Result<Option<BrokerOrder>, BrokerError> {
        Ok(shut(&self.book)
            .orders
            .iter()
            .find(|k| k.order.client_id == client_id)
            .map(|k| k.order.clone()))
    }

    async fn open_orders(&self) -> Result<Vec<BrokerOrder>, BrokerError> {
        Ok(shut(&self.book)
            .orders
            .iter()
            .filter(|k| k.order.open() || k.order.legs.iter().any(BrokerOrder::open))
            .map(|k| k.order.clone())
            .collect())
    }

    async fn positions(&self) -> Result<Vec<Position>, BrokerError> {
        Ok(shut(&self.book)
            .held
            .iter()
            .map(|(s, (q, avg))| Position { symbol: s.clone(), qty: *q, avg_price: *avg })
            .collect())
    }

    async fn replace_stop(&self, order_id: &str, stop: f64) -> Result<BrokerOrder, BrokerError> {
        let mut book = shut(&self.book);
        let o = Self::find(&mut book, order_id)
            .ok_or_else(|| BrokerError::Shape(format!("no order {order_id}")))?;
        o.stop_price = Some(stop);
        Ok(o.clone())
    }

    async fn cancel(&self, order_id: &str) -> Result<(), BrokerError> {
        let mut book = shut(&self.book);
        let now = self.now_ms.load(Ordering::Relaxed) / 1000;
        let o = Self::find(&mut book, order_id)
            .ok_or_else(|| BrokerError::Shape(format!("no order {order_id}")))?;
        if o.open() {
            o.status = "canceled".into();
        }
        if let Some(k) = book.orders.iter_mut().find(|k| k.order.id == order_id) {
            k.canceled = Some(now);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carried() -> Carried {
        Carried {
            symbol: "AAPL".into(),
            qty: 10.0,
            entry: 100.0,
            stop: 95.0,
            target: 110.0,
            price: 104.0,
        }
    }

    fn statuses(broker: &DemoBroker) -> Vec<(String, String)> {
        shut(&broker.book)
            .orders
            .iter()
            .map(|k| (k.order.kind.clone(), k.order.status.clone()))
            .collect()
    }

    #[test]
    fn carried_position_starts_with_its_profit_and_no_day_pnl() {
        let broker = DemoBroker::with_carried(10_000.0, &[carried()], 0);
        let (_, positions, orders) = broker.report();
        assert_eq!(positions[0]["avg_entry_price"], "100.00");
        assert_eq!(positions[0]["current_price"], "104.00");
        assert!(broker.day_pnl().abs() < 1e-9);
        assert!(orders.as_array().is_some_and(|o| o.iter().any(|o| o["limit_price"] == "110.00")));
    }

    #[test]
    fn target_fills_and_takes_the_stop_away() {
        let broker = DemoBroker::with_carried(10_000.0, &[carried()], 0);
        broker.tick(1_000, &BTreeMap::from([("AAPL".to_owned(), 110.5)]));
        assert!(shut(&broker.book).held.is_empty());
        let kinds = statuses(&broker);
        assert!(kinds.contains(&("limit".into(), "filled".into())));
        assert!(kinds.contains(&("stop".into(), "canceled".into())));
    }

    #[test]
    fn stop_fills_and_takes_the_target_away() {
        let broker = DemoBroker::with_carried(10_000.0, &[carried()], 0);
        broker.tick(1_000, &BTreeMap::from([("AAPL".to_owned(), 94.0)]));
        assert!(shut(&broker.book).held.is_empty());
        let kinds = statuses(&broker);
        assert!(kinds.contains(&("stop".into(), "filled".into())));
        assert!(kinds.contains(&("limit".into(), "canceled".into())));
    }
}
