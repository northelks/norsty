//! Signals on a series of closes, oldest first, the last one today's.

/// The return from the first close to the last; `None` for fewer than two or a price that
/// is not positive.
#[must_use]
pub fn total_return(closes: &[f64]) -> Option<f64> {
    let (first, last) = (*closes.first()?, *closes.last()?);
    (closes.len() > 1 && first > 0.0 && last > 0.0).then(|| last / first - 1.0)
}

/// Momentum: the return over the `lookback` days that ended `skip` days ago. The last month
/// is usually skipped, as it tends to reverse. Needs `lookback + skip + 1` closes.
#[must_use]
pub fn momentum(closes: &[f64], lookback: usize, skip: usize) -> Option<f64> {
    let end = closes.len().checked_sub(skip)?;
    let start = end.checked_sub(lookback + 1)?;
    total_return(&closes[start..end])
}

/// The mean and the sample standard deviation; `None` for fewer than two values.
#[must_use]
pub fn mean_and_deviation(values: &[f64]) -> Option<(f64, f64)> {
    if values.len() < 2 {
        return None;
    }
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let squares: f64 = values.iter().map(|x| (x - mean).powi(2)).sum();
    Some((mean, (squares / (values.len() - 1) as f64).sqrt()))
}

/// The standard deviation of the daily returns; `None` for fewer than three closes.
#[must_use]
pub fn volatility(closes: &[f64]) -> Option<f64> {
    if closes.len() < 3 || closes.iter().any(|c| *c <= 0.0) {
        return None;
    }
    let returns: Vec<f64> = closes.windows(2).map(|w| w[1] / w[0] - 1.0).collect();
    mean_and_deviation(&returns).map(|(_, deviation)| deviation)
}
