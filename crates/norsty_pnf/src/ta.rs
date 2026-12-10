//! Chart studies, one implementation for the backend and the app (through `norsty_ffi`).
//! Each value at bar `i` uses bars `0..=i` only; NaN until enough bars are in.

/// Simple moving average.
pub fn sma(x: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; x.len()];
    if n == 0 {
        return out;
    }
    let mut sum = 0.0;
    for i in 0..x.len() {
        sum += x[i];
        if i >= n {
            sum -= x[i - n];
        }
        if i + 1 >= n {
            out[i] = sum / n as f64;
        }
    }
    out
}

/// Exponential moving average seeded with the simple average of the first `n` values.
pub fn ema(x: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; x.len()];
    if n == 0 || x.len() < n {
        return out;
    }
    let k = 2.0 / (n as f64 + 1.0);
    let mut e = x[..n].iter().sum::<f64>() / n as f64;
    out[n - 1] = e;
    for i in n..x.len() {
        e = x[i] * k + e * (1.0 - k);
        out[i] = e;
    }
    out
}

/// Middle, upper and lower Bollinger bands: `n`-bar average ± `k` standard deviations.
pub fn bollinger(x: &[f64], n: usize, k: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let mid = sma(x, n);
    let mut up = vec![f64::NAN; x.len()];
    let mut lo = vec![f64::NAN; x.len()];
    if n == 0 {
        return (mid, up, lo);
    }
    for i in n.saturating_sub(1)..x.len() {
        let v: f64 = x[i + 1 - n..=i].iter().map(|v| (v - mid[i]).powi(2)).sum();
        let sd = (v / n as f64).sqrt();
        up[i] = mid[i] + k * sd;
        lo[i] = mid[i] - k * sd;
    }
    (mid, up, lo)
}

/// Wilder's relative strength index over `n` bars, 0..100.
pub fn rsi(x: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; x.len()];
    if n == 0 || x.len() <= n {
        return out;
    }
    let (mut gain, mut loss) = (0.0, 0.0);
    for i in 1..=n {
        let d = x[i] - x[i - 1];
        if d > 0.0 {
            gain += d;
        } else {
            loss -= d;
        }
    }
    let nf = n as f64;
    gain /= nf;
    loss /= nf;
    let value = |g: f64, l: f64| if l == 0.0 { 100.0 } else { 100.0 - 100.0 / (1.0 + g / l) };
    out[n] = value(gain, loss);
    for i in n + 1..x.len() {
        let d = x[i] - x[i - 1];
        gain = (gain * (nf - 1.0) + d.max(0.0)) / nf;
        loss = (loss * (nf - 1.0) + (-d).max(0.0)) / nf;
        out[i] = value(gain, loss);
    }
    out
}

/// Average true range over `n` bars.
pub fn atr(h: &[f64], l: &[f64], c: &[f64], n: usize) -> Vec<f64> {
    let len = c.len();
    let mut out = vec![f64::NAN; len];
    if n == 0 {
        return out;
    }
    let mut tr = vec![0.0; len];
    let mut sum = 0.0;
    for i in 0..len {
        let pc = if i == 0 { c[0] } else { c[i - 1] };
        tr[i] = h[i].max(pc) - l[i].min(pc);
        sum += tr[i];
        if i >= n {
            sum -= tr[i - n];
        }
        if i + 1 >= n {
            out[i] = sum / n as f64;
        }
    }
    out
}

/// The largest of 1, 2, 2.5, 5 × 10^k that does not exceed `v`.
pub fn nice_box_below(v: f64) -> f64 {
    let p = 10f64.powf(v.log10().floor());
    for m in [5.0, 2.5, 2.0, 1.0] {
        if m * p <= v * (1.0 + 1e-9) {
            return m * p;
        }
    }
    p
}

/// A P&F box from the average true range of the last `period` bars, rounded down to a
/// readable step; `None` with too few bars.
pub fn atr_box(h: &[f64], l: &[f64], c: &[f64], period: usize, factor: f64) -> Option<f64> {
    let n = c.len();
    if n < 2 {
        return None;
    }
    let from = 1.max(n.saturating_sub(period));
    let sum: f64 = (from..n)
        .map(|i| (h[i] - l[i]).max((h[i] - c[i - 1]).abs().max((l[i] - c[i - 1]).abs())))
        .sum();
    let a = sum / (n - from) as f64 * factor;
    (a > 0.0).then(|| nice_box_below(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basics() {
        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        let s = sma(&x, 3);
        assert!(s[1].is_nan() && (s[2] - 2.0).abs() < 1e-12 && (s[4] - 4.0).abs() < 1e-12);
        assert!((ema(&x, 3)[2] - 2.0).abs() < 1e-12);
        assert_eq!(rsi(&x, 2)[2], 100.0);
        assert_eq!(nice_box_below(3.7), 2.5);
        assert_eq!(nice_box_below(0.06), 0.05);
    }
}
