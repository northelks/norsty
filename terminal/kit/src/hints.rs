//! Hint mode (plan 3.3, like Vimium): anything clickable can register where it was
//! painted and what it does; F shows letter labels over them, typing a label runs it.
//! Targets are collected anew every frame; the overlay uses the last frame's list.

use std::cell::RefCell;

use gpui::{Bounds, IntoElement, Pixels, SharedString, Styled, canvas};

thread_local! {
    static TARGETS: RefCell<Vec<(Bounds<Pixels>, SharedString)>> = const { RefCell::new(Vec::new()) };
}

/// Take last frame's targets and start a new list.
pub fn take() -> Vec<(Bounds<Pixels>, SharedString)> {
    TARGETS.with(|t| std::mem::take(&mut *t.borrow_mut()))
}

/// An invisible child that records its parent's bounds under `action` (absolute, fills
/// the parent: give the parent `.relative()`).
pub fn mark(action: impl Into<SharedString>) -> impl IntoElement {
    let a: SharedString = action.into();
    canvas(move |b, _, _| TARGETS.with(|t| t.borrow_mut().push((b, a.clone()))), |_, _, _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

/// Labels for n targets: home-row letters first, two letters each.
pub fn labels(n: usize) -> Vec<String> {
    let k = "asdfghjklqwertyuiopzxcvbnm".as_bytes();
    (0..n)
        .map(|i| format!("{}{}", k[i / k.len() % k.len()] as char, k[i % k.len()] as char))
        .collect()
}
