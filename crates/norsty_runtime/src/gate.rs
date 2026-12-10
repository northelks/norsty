//! The model calls in flight per provider: a slot is granted to the highest priority
//! waiting, in order of arrival within a priority. A call holds its slot to the end: a
//! model call is never cut in the middle.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::oneshot;

use crate::Priority;

#[derive(Debug)]
struct Waiter {
    priority: Priority,
    seq: Reverse<u64>,
    wake: oneshot::Sender<()>,
}

impl PartialEq for Waiter {
    fn eq(&self, other: &Self) -> bool {
        (self.priority, self.seq) == (other.priority, other.seq)
    }
}
impl Eq for Waiter {}
impl PartialOrd for Waiter {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Waiter {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.priority, self.seq).cmp(&(other.priority, other.seq))
    }
}

#[derive(Debug)]
struct Inner {
    free: usize,
    seq: u64,
    queue: BinaryHeap<Waiter>,
}

/// A priority gate with `slots` places.
#[derive(Debug, Clone)]
pub struct Gate {
    inner: Arc<Mutex<Inner>>,
}

/// A held slot; dropping it hands the slot to the next waiter.
#[derive(Debug)]
pub struct Slot {
    gate: Gate,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.gate.release();
    }
}

/// A waiter in the queue. Dropped after its wake-up but before it took the slot (the
/// call was cancelled), it hands the slot on, so a cancelled call never leaks one.
struct Waiting {
    gate: Gate,
    woken: Option<oneshot::Receiver<()>>,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some(mut woken) = self.woken.take() {
            woken.close();
            if woken.try_recv().is_ok() {
                self.gate.release();
            }
        }
    }
}

impl Gate {
    #[must_use]
    pub fn new(slots: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                free: slots.max(1),
                seq: 0,
                queue: BinaryHeap::new(),
            })),
        }
    }

    pub async fn enter(&self, priority: Priority) -> Slot {
        let woken = {
            let mut inner = self.inner.lock();
            if inner.free > 0 && inner.queue.is_empty() {
                inner.free -= 1;
                return Slot { gate: self.clone() };
            }
            let (wake, woken) = oneshot::channel();
            inner.seq += 1;
            let seq = Reverse(inner.seq);
            inner.queue.push(Waiter { priority, seq, wake });
            woken
        };
        let mut waiting = Waiting { gate: self.clone(), woken: Some(woken) };
        if let Some(woken) = waiting.woken.as_mut()
            && woken.await.is_err()
        {
            tracing::warn!("a gate waiter lost its wake-up");
        }
        waiting.woken = None;
        Slot { gate: self.clone() }
    }

    fn release(&self) {
        let mut inner = self.inner.lock();
        while let Some(next) = inner.queue.pop() {
            // A waiter whose task is gone no longer wants the slot.
            if next.wake.send(()).is_ok() {
                return;
            }
        }
        inner.free += 1;
    }

    /// Waiting calls.
    #[must_use]
    pub fn queued(&self) -> usize {
        self.inner.lock().queue.len()
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future as _;

    use super::*;

    #[tokio::test]
    async fn a_trading_call_goes_before_a_batch_call() {
        let gate = Gate::new(1);
        let held = gate.enter(Priority::Batch).await;
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut tasks = Vec::new();
        for (p, name) in [
            (Priority::Batch, "batch-1"),
            (Priority::Batch, "batch-2"),
            (Priority::Trading, "trading"),
        ] {
            let (gate, order) = (gate.clone(), Arc::clone(&order));
            tasks.push(tokio::spawn(async move {
                let _slot = gate.enter(p).await;
                order.lock().push(name);
            }));
            tokio::task::yield_now().await;
        }
        while gate.queued() < 3 {
            tokio::task::yield_now().await;
        }
        drop(held);
        for t in tasks {
            t.await.unwrap();
        }
        assert_eq!(*order.lock(), vec!["trading", "batch-1", "batch-2"]);
    }

    #[test]
    fn a_waiter_cancelled_after_its_wake_up_hands_the_slot_on() {
        let gate = Gate::new(1);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let mut first = Box::pin(gate.enter(Priority::Batch));
        let std::task::Poll::Ready(held) = first.as_mut().poll(&mut cx) else {
            panic!("a free gate lets the first in")
        };
        let mut second = Box::pin(gate.enter(Priority::Batch));
        assert!(second.as_mut().poll(&mut cx).is_pending());
        drop(held);
        // Woken, then cancelled before it ran again.
        drop(second);
        let mut third = Box::pin(gate.enter(Priority::Batch));
        assert!(third.as_mut().poll(&mut cx).is_ready(), "the slot came back");
    }
}
