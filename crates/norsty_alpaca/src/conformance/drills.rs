//! The fault drills (M4.8, X10): each states its hypothesis, plays the fault through the
//! subject's [`Faults`] and checks the result and the invariants afterwards. A subject that
//! cannot play a fault skips its drill. [`stale_stream`] needs no broker: it drills the
//! live bar clock of the host.

use std::path::Path;

use norsty_orders::BrokerOrder;
use norsty_orders::broker::Broker;
use norsty_orders::path::{Placed, Refusal, Venue};

use super::{Check, Subject, broken, intent, path};

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

const NO_FAULTS: &str = "skipped: the subject plays no faults";

/// The link is cut: nothing piles up blind; once back, one order per intent.
pub async fn link_cut<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    const NAME: &str = "link cut";
    const HYPOTHESIS: &str = "With the link to the broker cut, no order piles up blind; once it is back, each intent is one order";
    let Some(f) = s.faults() else {
        return Ok(Check::skipped(NAME, HYPOTHESIS, NO_FAULTS));
    };
    let p = path(s, dir, Venue::Emu)?;
    f.link(false);
    let mut notes = Vec::new();
    for k in 0..3 {
        let r = p.place(&intent("cut"), 0.0).await;
        notes.push(format!(
            "try {}: {}",
            k + 1,
            r.err().map_or("sent?!".into(), |e| e.to_string())
        ));
    }
    let blind = s.all_orders().len();
    f.link(true);
    let rec = p.reconcile().await.map_err(err)?;
    let sent = matches!(p.place(&intent("cut"), 0.0).await, Ok(Placed::Sent(_)));
    let again = matches!(p.place(&intent("cut"), 0.0).await, Ok(Placed::Existing(_)));
    notes.push(format!(
        "orders kept while down: {blind}; lost intents after: {}; sent once back: {sent}; the retry found it: {again}",
        rec.lost.len()
    ));
    let b = broken(s, &p).await;
    Ok(Check::new(
        NAME,
        HYPOTHESIS,
        blind == 0 && sent && again && s.all_orders().len() == 1,
        notes,
        b,
    ))
}

/// The clock is off: live does not start.
pub async fn clock_off<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    const NAME: &str = "clock off";
    const HYPOTHESIS: &str = "With the clock 5 s off the broker's, live trading refuses to start";
    let Some(f) = s.faults() else {
        return Ok(Check::skipped(NAME, HYPOTHESIS, NO_FAULTS));
    };
    let p = path(s, dir, Venue::Live)?;
    p.confirm_live("conformance", &p.confirmation_text("conformance")).map_err(err)?;
    f.clock_offset(5_000);
    let before = f.submits();
    let check = p.check_clock().await;
    let placed = p.place(&intent("clock"), 0.0).await;
    let notes = vec![
        format!(
            "clock check: {}",
            check.as_ref().err().map_or("passed?!".into(), ToString::to_string)
        ),
        format!("an order: {}", placed.as_ref().err().map_or("sent?!".into(), ToString::to_string)),
    ];
    let b = broken(s, &p).await;
    Ok(Check::new(
        NAME,
        HYPOTHESIS,
        matches!(check, Err(Refusal::Clock(_)))
            && matches!(placed, Err(Refusal::Clock(_)))
            && f.submits() == before,
        notes,
        b,
    ))
}

/// The journal's disk refuses writes: no order leaves, the stops at the broker stay.
pub async fn journal_full<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    let p = path(s, dir, Venue::Emu)?;
    p.place(&intent("before"), 0.0).await.map_err(err)?;
    s.settle();
    let before = s.all_orders().len();
    // A full disk, played as a journal that cannot be written.
    let jp = p.journal().path().to_path_buf();
    let mut perm = std::fs::metadata(&jp).map_err(err)?.permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&jp, perm.clone()).map_err(err)?;
    let mut it = intent("during");
    it.symbol = "MSFT".into();
    it.price = 400.0;
    it.qty = 5.0;
    it.stop_loss = Some(380.0);
    it.take_profit = None;
    let r = p.place(&it, 0.0).await;
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "the drill gives back the write it took away"
    )]
    perm.set_readonly(false);
    std::fs::set_permissions(&jp, perm).map_err(err)?;
    let sent_during = s.all_orders().len() - before;
    let notes = vec![
        format!(
            "the order during the fault: {}",
            r.as_ref().err().map_or("sent?!".into(), ToString::to_string)
        ),
        format!("orders sent during the fault: {sent_during}"),
    ];
    let b = broken(s, &p).await;
    Ok(Check::new(
        "journal full",
        "When the journal cannot be written, no order leaves, and the positions keep their stops at the broker",
        matches!(r, Err(Refusal::Journal(_))) && sent_during == 0,
        notes,
        b,
    ))
}

async fn held<S: Subject>(s: &S, symbol: &str) -> f64 {
    s.broker()
        .positions()
        .await
        .unwrap_or_default()
        .iter()
        .find(|x| x.symbol == symbol)
        .map_or(0.0, |x| x.qty)
}

/// The broker fills part of an entry: the filled part is protected.
pub async fn partial_fill<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    const NAME: &str = "partial fill";
    const HYPOTHESIS: &str =
        "A partly filled entry leaves the filled shares with a stop at the broker";
    let Some(f) = s.faults() else {
        return Ok(Check::skipped(NAME, HYPOTHESIS, NO_FAULTS));
    };
    let p = path(s, dir, Venue::Emu)?;
    f.partial(Some(0.5));
    let r = p.place(&intent("partial"), 0.0).await.map_err(err)?;
    let held = held(s, "AAPL").await;
    let notes = vec![format!(
        "status {}; held {held} of 10",
        match &r {
            Placed::Sent(o) | Placed::Existing(o) => o.status.clone(),
        }
    )];
    let b = broken(s, &p).await;
    Ok(Check::new(NAME, HYPOTHESIS, held > 0.0 && held < 10.0, notes, b))
}

/// A halt while an entry is partly filled: the rest and its full-size legs are cancelled,
/// the filled shares keep a stop of their own (7.6).
pub async fn halt_partial<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    const NAME: &str = "halt with a partial entry";
    const HYPOTHESIS: &str = "A halt cancels the unfilled rest and its full-size legs, and the filled shares keep a stop";
    let Some(f) = s.faults() else {
        return Ok(Check::skipped(NAME, HYPOTHESIS, NO_FAULTS));
    };
    let p = path(s, dir, Venue::Emu)?;
    f.partial(Some(0.5));
    p.place(&intent("halt-partial"), 0.0).await.map_err(err)?;
    let cancelled = p.halt("conformance").await.map_err(err)?;
    let held = held(s, "AAPL").await;
    let open: Vec<BrokerOrder> = s.all_orders().into_iter().filter(BrokerOrder::open).collect();
    let stops = open.iter().filter(|o| o.stop_price.is_some() && o.qty == held).count();
    let full_legs =
        open.iter().flat_map(|o| o.legs.iter()).filter(|l| l.open() && l.qty > held).count();
    let notes = vec![format!(
        "cancelled {}, held {held}, stops for {held}: {stops}, open full-size legs: {full_legs}",
        cancelled.len(),
    )];
    let b = broken(s, &p).await;
    Ok(Check::new(
        NAME,
        HYPOTHESIS,
        cancelled.len() == 1 && held > 0.0 && stops == 1 && full_legs == 0,
        notes,
        b,
    ))
}

/// The broker refuses an order, and a symbol is halted by the exchange.
pub async fn broker_refusals<S: Subject>(s: &S, dir: &Path) -> Result<Check, String> {
    const NAME: &str = "broker refusals";
    const HYPOTHESIS: &str = "A refused order and a halted symbol are reported and not retried blindly; other symbols still trade";
    let Some(f) = s.faults() else {
        return Ok(Check::skipped(NAME, HYPOTHESIS, NO_FAULTS));
    };
    let p = path(s, dir, Venue::Emu)?;
    f.reject_next("insufficient buying power");
    let r1 = p.place(&intent("rejected"), 0.0).await;
    f.halt_symbol("AAPL");
    let r2 = p.place(&intent("halted"), 0.0).await;
    let mut m = intent("other");
    m.symbol = "MSFT".into();
    m.price = 400.0;
    m.qty = 5.0;
    m.stop_loss = Some(380.0);
    let r3 = p.place(&m, 0.0).await;
    let notes = vec![
        format!(
            "a rejected order: {}",
            r1.as_ref().err().map_or("sent?!".into(), ToString::to_string)
        ),
        format!(
            "a halted symbol: {}",
            r2.as_ref().err().map_or("sent?!".into(), ToString::to_string)
        ),
        format!("another symbol meanwhile: {}", if r3.is_ok() { "sent" } else { "refused" }),
    ];
    let b = broken(s, &p).await;
    Ok(Check::new(NAME, HYPOTHESIS, r1.is_err() && r2.is_err() && r3.is_ok(), notes, b))
}

/// The data stream drops: the live clock evaluates nothing until the gap is backfilled.
pub fn stale_stream() -> Check {
    use norsty_core::live_clock::{BarClock, Tick};
    let t0 = 1_800_000_000 / 60 * 60;
    let mut c = BarClock::new(3_000, |_| true);
    c.follow("AAPL", t0 * 1000);
    c.disconnected((t0 + 10) * 1000);
    let during = c.tick((t0 + 600) * 1000);
    let gaps = c.reconnected((t0 + 603) * 1000);
    let held = c.tick((t0 + 700) * 1000);
    let notes = vec![format!(
        "bars evaluated while down: {}; gaps reported on the reconnect: {}; bars evaluated before the backfill: {}",
        during.len(),
        gaps.iter().filter(|g| matches!(g, Tick::Gap { .. })).count(),
        held.len()
    )];
    Check::new(
        "stale stream",
        "While the stream is down and until its gap is backfilled, no strategy sees a bar",
        during.is_empty() && gaps.len() == 1 && held.is_empty(),
        notes,
        Vec::new(),
    )
}
