//! A program made ready to run on a series: when it declares a benchmark (`(relative
//! "SPY")`, book ch. 7) the benchmark's daily closes come from the same market, aligned to
//! the series' days. The benchmark is taken as traded: an ETF benchmark rarely splits.

use std::collections::HashMap;

use crate::gates::Market;

/// The day of an epoch second, to match two daily series.
const fn day(t: i64) -> i64 {
    t.div_euclid(86_400)
}

/// The benchmark's close on each of `times`' days, NaN where it has none.
#[must_use]
pub fn aligned(times: &[i64], benchmark_times: &[i64], benchmark_closes: &[f64]) -> Vec<f64> {
    let by_day: HashMap<i64, f64> =
        benchmark_times.iter().map(|t| day(*t)).zip(benchmark_closes.iter().copied()).collect();
    times.iter().map(|t| by_day.get(&day(*t)).copied().unwrap_or(f64::NAN)).collect()
}

/// `program` ready to run on a series of `times`, its benchmark's closes given when it
/// declares one and the market has it (without them its RS conditions never hold).
#[must_use]
pub fn running(
    program: &norsty_dsl::Program,
    market: &dyn Market,
    times: &[i64],
) -> norsty_dsl::Running {
    let running = norsty_dsl::Running::new(program.clone());
    let Some(benchmark) = &program.relative else { return running };
    match market.daily(benchmark) {
        Ok(series) => {
            let closes: Vec<f64> = series.bars.iter().map(|b| b.close).collect();
            running.with_benchmark(aligned(times, &series.times, &closes))
        }
        Err(_) => running,
    }
}

#[cfg(test)]
mod tests {
    use super::aligned;

    #[test]
    fn a_day_the_benchmark_lacks_is_nan() {
        let got = aligned(
            &[86_400, 2 * 86_400 + 60, 3 * 86_400],
            &[86_400 + 30, 3 * 86_400],
            &[10.0, 12.0],
        );
        assert_eq!(got[0], 10.0);
        assert!(got[1].is_nan());
        assert_eq!(got[2], 12.0);
    }
}
