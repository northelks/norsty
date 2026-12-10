//! Corporate actions: splits (forward and reverse) and cash dividends.
//!
//! `meta/splits.parquet`: symbol, ex_date, ratio (new shares per old share: 4.0 for a 4:1
//! split, 0.125 for a 1:8 reverse split). `meta/dividends.parquet`: symbol, ex_date, rate,
//! special, payable_date. Prices stay raw; readers apply these on the fly.

use jiff::ToSpan;
use jiff::civil::Date;

use crate::IngestError;
use crate::client::DataClient;
use crate::layout::{Layout, d, history_start};
use crate::write::merge_write;
use norsty_data::pq::{Col, Frame, parse_date};

/// Downloads `[start, end]` in yearly windows and upserts both tables.
pub fn fetch(
    client: &DataClient,
    layout: &Layout,
    start: Date,
    end: Date,
) -> Result<(usize, usize), IngestError> {
    // (symbol, ex_date, ratio) and (symbol, ex_date, rate, special, payable_date).
    let mut sa: Vec<(Option<String>, Option<i32>, f64)> = Vec::new();
    let mut da: Vec<(Option<String>, Option<i32>, f64, bool, Option<i32>)> = Vec::new();
    let (mut ns, mut nd) = (0, 0);
    {
        let mut a = start;
        while a <= end {
            let b = d(a.year(), 12, 31).min(end);
            // Plan 6.11: the source's rows; the yearly windows and the store stay here.
            let (splits, dividends) = client
                .bars_source()
                .corporate_actions(client, &a.to_string(), &b.to_string())
                .map_err(crate::client::from_fetch)?;
            for r in splits {
                sa.push((Some(r.symbol), parse_date(&r.ex_date), r.ratio));
                ns += 1;
            }
            for r in dividends {
                da.push((
                    Some(r.symbol),
                    parse_date(&r.ex_date),
                    r.rate,
                    r.special,
                    r.payable_date.as_deref().and_then(parse_date),
                ));
                nd += 1;
            }
            a = b.checked_add(1.day()).unwrap_or(b);
            if b == end {
                break;
            }
        }
    }
    let splits = Frame::new()
        .with("symbol", Col::Str(sa.iter().map(|r| r.0.clone()).collect()))
        .with("ex_date", Col::Date(sa.iter().map(|r| r.1).collect()))
        .with("ratio", Col::F64(sa.iter().map(|r| Some(r.2)).collect()));
    let dividends = Frame::new()
        .with("symbol", Col::Str(da.iter().map(|r| r.0.clone()).collect()))
        .with("ex_date", Col::Date(da.iter().map(|r| r.1).collect()))
        .with("rate", Col::F64(da.iter().map(|r| Some(r.2)).collect()))
        .with("special", Col::Bool(da.iter().map(|r| Some(r.3)).collect()))
        .with("payable_date", Col::Date(da.iter().map(|r| r.4).collect()));
    merge_write(&splits, &layout.meta_file("splits"), &["symbol", "ex_date"], &[], false)?;
    merge_write(&dividends, &layout.meta_file("dividends"), &["symbol", "ex_date"], &[], false)?;
    Ok((ns, nd))
}

pub fn backfill(
    client: &DataClient,
    layout: &Layout,
    today: Date,
) -> Result<(usize, usize), IngestError> {
    fetch(client, layout, history_start(), today.checked_add(90.days()).unwrap_or(today))
}

/// The last 30 days (late entries) and what is announced for the next 90.
pub fn tail(
    client: &DataClient,
    layout: &Layout,
    today: Date,
) -> Result<(usize, usize), IngestError> {
    fetch(
        client,
        layout,
        today.checked_sub(30.days()).unwrap_or(today),
        today.checked_add(90.days()).unwrap_or(today),
    )
}
