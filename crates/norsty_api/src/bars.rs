//! A symbol's daily bars as traded: raw prices, their times, and the splits as the bars at
//! which they became known.

use std::path::Path;

use norsty_pnf::Bar;
use norsty_pnf::adjust::Split;

/// The bars as traded, their times and the splits as bar indices.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub bars: Vec<Bar>,
    pub times: Vec<i64>,
    pub splits: Vec<Split>,
}

/// The daily bars of `symbol` from the store at `root`, from a day (`YYYY-MM-DD`) on.
pub fn load(root: &Path, symbol: &str, from: Option<&str>) -> anyhow::Result<Loaded> {
    let store = norsty_data::Store::open(root)?;
    let raw = store.bars(
        symbol,
        "1d",
        from,
        None,
        None,
        norsty_data::SessionSel::Rth,
        norsty_data::Adjust::Raw,
    )?;
    anyhow::ensure!(!raw.c.is_empty(), "no daily bars of {symbol} in {}", root.display());
    let bars: Vec<Bar> = (0..raw.c.len())
        .map(|i| Bar { open: raw.o[i], high: raw.h[i], low: raw.l[i], close: raw.c[i] })
        .collect();
    let dates: Vec<jiff::civil::Date> = raw
        .t
        .iter()
        .map(|t| {
            Ok(jiff::Timestamp::from_second(*t)?.to_zoned_datetime(jiff::tz::TimeZone::UTC).date())
        })
        .collect::<Result<_, jiff::Error>>()?;
    let splits = store
        .splits(symbol)?
        .into_iter()
        .filter_map(|(day, ratio)| {
            let bar = dates.iter().position(|d| *d >= day)?;
            (bar > 0).then_some(Split { bar, ratio })
        })
        .collect();
    Ok(Loaded { bars, times: raw.t, splits })
}
