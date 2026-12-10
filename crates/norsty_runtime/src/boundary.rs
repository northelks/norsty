//! Answers enter a strategy only at a bar's boundary. A model answers whenever it answers;
//! the strategy sees the answers that arrived by the bar's close, ordered by (answer time,
//! call id), so a live run and its replay hand them over in the same order at the same bar.

/// Answers waiting for their bar.
#[derive(Debug, Clone)]
pub struct Boundary<T> {
    waiting: Vec<(i64, u64, T)>,
}

impl<T> Default for Boundary<T> {
    fn default() -> Self {
        Self { waiting: Vec::new() }
    }
}

impl<T> Boundary<T> {
    /// An answer that arrived at `answered_at` (ms) for call `call`.
    pub fn push(&mut self, answered_at: i64, call: u64, answer: T) {
        self.waiting.push((answered_at, call, answer));
    }

    /// The answers known by the bar closing at `bar_close` (ms), in order; later ones wait.
    pub fn release(&mut self, bar_close: i64) -> Vec<T> {
        self.waiting.sort_by_key(|(at, call, _)| (*at, *call));
        let n = self.waiting.partition_point(|(at, _, _)| *at <= bar_close);
        self.waiting.drain(..n).map(|(_, _, answer)| answer).collect()
    }

    #[must_use]
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_wait_for_the_bar_and_keep_their_order() {
        let mut b = Boundary::default();
        b.push(150, 2, "b");
        b.push(120, 7, "a");
        b.push(150, 1, "c-first-by-id");
        b.push(400, 3, "late");
        assert_eq!(b.release(100), Vec::<&str>::new());
        assert_eq!(b.release(200), vec!["a", "c-first-by-id", "b"]);
        assert_eq!(b.waiting(), 1);
        assert_eq!(b.release(400), vec!["late"]);
    }
}
