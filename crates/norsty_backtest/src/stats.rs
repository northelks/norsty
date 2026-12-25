//! Statistics of honest research: the per-bar Sharpe and the deflated Sharpe (Bailey and
//! López de Prado, 2014).

use norsty_market::signals::mean_and_deviation;

/// `x` rounded to `nd` decimals the way the reports print it.
fn round(x: f64, nd: usize) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{x:.nd$}").parse().unwrap_or(x)
}

// A rounded Euler–Mascheroni constant: the reference results were computed with it.
#[expect(
    clippy::approx_constant,
    reason = "the reference results were computed with this rounding"
)]
const EULER: f64 = 0.577_215_664_9;

/// The per-bar returns of an equity curve that starts from `cash`.
#[must_use]
pub fn equity_returns(equity: &[f64], cash: f64) -> Vec<f64> {
    std::iter::once(&cash)
        .chain(equity)
        .zip(equity)
        .map(|(before, after)| after / before - 1.0)
        .collect()
}

/// Per-bar Sharpe (not annualised).
#[must_use]
pub fn sharpe(rets: &[f64]) -> f64 {
    match mean_and_deviation(rets) {
        Some((mean, deviation)) if deviation > 0.0 => mean / deviation,
        _ => 0.0,
    }
}

fn moments(rets: &[f64]) -> (f64, f64) {
    let n = rets.len();
    if n < 3 {
        return (0.0, 3.0);
    }
    let m = rets.iter().copied().sum::<f64>() / n as f64;
    let s = (rets.iter().map(|r| (r - m).powi(2)).sum::<f64>() / n as f64).sqrt();
    if s == 0.0 {
        return (0.0, 3.0);
    }
    let skew = rets.iter().map(|r| ((r - m) / s).powi(3)).sum::<f64>() / n as f64;
    let kurt = rets.iter().map(|r| ((r - m) / s).powi(4)).sum::<f64>() / n as f64;
    (skew, kurt)
}

/// The standard normal CDF.
fn norm_cdf(x: f64) -> f64 {
    0.5 * (1.0 + libm::erf(x / std::f64::consts::SQRT_2))
}

/// The standard normal quantile (Wichura's AS241).
#[expect(
    clippy::excessive_precision,
    reason = "the coefficients are copied as AS241 publishes them"
)]
fn norm_inv(p: f64) -> f64 {
    let q = p - 0.5;
    if q.abs() <= 0.425 {
        let r = 0.180_625 - q * q;
        let num = (((((((2_509.080_928_730_122_7 * r + 33_430.575_583_588_128) * r
            + 67_265.770_927_008_7)
            * r
            + 45_921.953_931_549_87)
            * r
            + 13_731.693_765_509_461)
            * r
            + 1_971.590_950_306_551_3)
            * r
            + 133.141_667_891_784_38)
            * r
            + 3.387_132_872_796_366_5)
            * q;
        let den = ((((((5_226.495_278_852_545 * r + 28_729.085_735_721_943) * r
            + 39_307.895_800_092_71)
            * r
            + 21_213.794_301_586_597)
            * r
            + 5_394.196_021_424_751)
            * r
            + 687.187_007_492_057_9)
            * r
            + 42.313_330_701_600_91)
            * r
            + 1.0;
        return num / den;
    }
    let mut r = if q <= 0.0 { p } else { 1.0 - p };
    r = (-r.ln()).sqrt();
    let x = if r <= 5.0 {
        r -= 1.6;
        let num = ((((((7.745_450_142_783_414e-4 * r + 0.022_723_844_989_269_184) * r
            + 0.241_780_725_177_450_6)
            * r
            + 1.270_458_252_452_368_4)
            * r
            + 3.647_848_324_763_204_5)
            * r
            + 5.769_497_221_460_691)
            * r
            + 4.630_337_846_156_546)
            * r
            + 1.423_437_110_749_683_5;
        let den = ((((((1.050_750_071_644_416_9e-9 * r + 5.475_938_084_995_345e-4) * r
            + 0.015_198_666_563_616_457)
            * r
            + 0.148_103_976_427_480_08)
            * r
            + 0.689_767_334_985_1)
            * r
            + 1.676_384_830_183_803_8)
            * r
            + 2.053_191_626_637_759)
            * r
            + 1.0;
        num / den
    } else {
        r -= 5.0;
        let num = ((((((2.010_334_399_292_288_1e-7 * r + 2.711_555_568_743_487_6e-5) * r
            + 0.001_242_660_947_388_078_4)
            * r
            + 0.026_532_189_526_576_124)
            * r
            + 0.296_560_571_828_504_9)
            * r
            + 1.784_826_539_917_291_3)
            * r
            + 5.463_784_911_164_114)
            * r
            + 6.657_904_643_501_103;
        let den = ((((((2.044_263_103_389_939_7e-15 * r + 1.421_511_758_316_446e-7) * r
            + 1.846_318_317_510_054_8e-5)
            * r
            + 7.868_691_311_456_133e-4)
            * r
            + 0.014_875_361_290_850_615)
            * r
            + 0.136_929_880_922_735_8)
            * r
            + 0.599_832_206_555_888)
            * r
            + 1.0;
        num / den
    };
    if q < 0.0 { -x } else { x }
}

/// The per-bar Sharpe the best of `sharpes.len()` tries would show by luck alone (the
/// expected maximum, Bailey and López de Prado); 0 for fewer than two tries.
#[must_use]
pub fn expected_max_sharpe(sharpes: &[f64]) -> f64 {
    let Some((_, deviation)) = mean_and_deviation(sharpes) else { return 0.0 };
    let nf = sharpes.len() as f64;
    deviation
        * ((1.0 - EULER) * norm_inv(1.0 - 1.0 / nf)
            + EULER * norm_inv(1.0 - 1.0 / (nf * std::f64::consts::E)))
}

/// The chance that the best variant's per-bar Sharpe beats the best expected from luck
/// among `sharpes.len()` tries.
#[must_use]
pub fn deflated_sharpe(best: &[f64], sharpes: &[f64]) -> Option<f64> {
    let (n, t) = (sharpes.len(), best.len());
    if n < 2 || t < 10 {
        return None;
    }
    let (skew, kurtosis) = moments(best);
    deflated(sharpe(best), expected_max_sharpe(sharpes), t, skew, kurtosis).map(|d| round(d, 4))
}

/// The deflated Sharpe of a per-bar Sharpe `sr` over `t` bars with returns of `skew` and
/// `kurtosis` (not excess), against the luck threshold `sr0`; `None` when the moments make
/// the variance estimate meaningless.
#[must_use]
pub fn deflated(sr: f64, sr0: f64, t: usize, skew: f64, kurtosis: f64) -> Option<f64> {
    let den = 1.0 - skew * sr + (kurtosis - 1.0) / 4.0 * sr * sr;
    (den > 0.0 && t > 1).then(|| norm_cdf((sr - sr0) * ((t - 1) as f64).sqrt() / den.sqrt()))
}
