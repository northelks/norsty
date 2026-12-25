//! Which stocks a portfolio takes.

/// The indices of the `n` highest scores, best first; equal scores keep their order.
#[must_use]
pub fn top(scores: &[Option<f64>], n: usize) -> Vec<usize> {
    let mut ranked: Vec<(usize, f64)> = scores
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.filter(|s| s.is_finite()).map(|s| (i, s)))
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked.into_iter().take(n).map(|(i, _)| i).collect()
}
