//! The host side of the download on a source that answers from memory (plan C12, item 6):
//! what the jobs write, given what a source returns. The rows are synthetic, in the shape
//! the Alpaca source gives them; no market data.

use std::sync::{Arc, Mutex};

use norsty_ingest::client::{DataClient, Endpoint};
use norsty_ingest::layout::{Calendar, Layout, d};
use norsty_ingest::source::{
    AssetRow, BarRow, CalendarDay, DividendRow, Fetch, FetchError, MarketDownload, NewsRow,
    SplitRow,
};
use norsty_ingest::{IngestError, bars, meta};

/// A listing: the active symbols, then the inactive ones.
type Listing = (Vec<AssetRow>, Vec<AssetRow>);

/// Answers from memory; the listing may change between calls, as a real one does.
#[derive(Debug, Default)]
struct Recorded {
    bars: Vec<BarRow>,
    calendar: Vec<CalendarDay>,
    listing: Mutex<Listing>,
    stopped: bool,
}

impl MarketDownload for Recorded {
    fn name(&self) -> &str {
        "recorded"
    }

    fn bar_rows(
        &self,
        _http: &dyn Fetch,
        symbols: &[String],
        _tf: &str,
        _start: &str,
        _end: &str,
        _feed: &str,
    ) -> Result<Vec<BarRow>, FetchError> {
        if self.stopped {
            return Err(FetchError::Stopped);
        }
        Ok(self.bars.iter().filter(|b| symbols.contains(&b.symbol)).cloned().collect())
    }

    fn news_rows(
        &self,
        _http: &dyn Fetch,
        _start: &str,
        _end: &str,
    ) -> Result<Vec<NewsRow>, FetchError> {
        Ok(Vec::new())
    }

    fn calendar(
        &self,
        _http: &dyn Fetch,
        _start: &str,
        _end: &str,
    ) -> Result<Vec<CalendarDay>, FetchError> {
        Ok(self.calendar.clone())
    }

    fn assets(&self, _http: &dyn Fetch, active: bool) -> Result<Vec<AssetRow>, FetchError> {
        let listing = self.listing.lock().unwrap();
        Ok(if active { listing.0.clone() } else { listing.1.clone() })
    }

    fn corporate_actions(
        &self,
        _http: &dyn Fetch,
        _start: &str,
        _end: &str,
    ) -> Result<(Vec<SplitRow>, Vec<DividendRow>), FetchError> {
        Ok((Vec::new(), Vec::new()))
    }
}

fn client(source: Arc<Recorded>) -> DataClient {
    let endpoint = Endpoint {
        bars: source,
        data_url: "http://127.0.0.1:9".into(),
        headers: reqwest::header::HeaderMap::new(),
        rpm: 60_000,
    };
    DataClient::new(endpoint, None).unwrap()
}

fn bar(symbol: &str, day: &str, close: f64) -> BarRow {
    BarRow {
        symbol: symbol.into(),
        t: format!("{day}T05:00:00Z"),
        o: close,
        h: close + 1.0,
        l: close - 1.0,
        c: close,
        v: 1_000_000.0,
        n: Some(100),
        vw: Some(close),
    }
}

fn asset(symbol: &str) -> AssetRow {
    AssetRow {
        symbol: symbol.into(),
        name: format!("{symbol} Inc."),
        exchange: "NASDAQ".into(),
        tradable: true,
        fractionable: true,
        shortable: true,
        easy_to_borrow: true,
        marginable: true,
        has_options: false,
    }
}

#[test]
fn the_calendar_keeps_its_hours_and_fills_in_missing_ones() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path());
    let half_day = CalendarDay {
        date: "2024-11-29".into(),
        open: "0930".into(),
        close: "1300".into(),
        ..CalendarDay::default()
    };
    let unsaid = CalendarDay { date: "2024-12-02".into(), ..CalendarDay::default() };
    let source = Arc::new(Recorded { calendar: vec![half_day, unsaid], ..Recorded::default() });
    assert_eq!(meta::refresh_calendar(&client(source), &layout).unwrap(), 2);
    let calendar = Calendar::load(&layout).unwrap();
    assert_eq!(calendar.days, vec![d(2024, 11, 29), d(2024, 12, 2)]);
    // The half day after Thanksgiving closes at 13:00 New York; a day the source left
    // empty closes at the regular 16:00.
    let hour = |day| calendar.close(day).to_zoned_datetime(norsty_ingest::layout::ny()).hour();
    assert_eq!(hour(d(2024, 11, 29)), 13);
    assert_eq!(hour(d(2024, 12, 2)), 16);
}

#[test]
fn daily_batches_combine_into_one_row_a_symbol_and_day() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path());
    let source = Arc::new(Recorded {
        bars: vec![
            bar("AAA", "2024-12-02", 10.0),
            bar("AAA", "2024-12-03", 11.0),
            bar("BBB", "2024-12-02", 20.0),
        ],
        ..Recorded::default()
    });
    let client = client(source);
    // Two batches name AAA: its rows come twice and are kept once.
    assert_eq!(bars::daily_job(&client, &layout, "x0000", "AAA,BBB", d(2024, 12, 3)).unwrap(), 3);
    assert_eq!(bars::daily_job(&client, &layout, "x0001", "AAA", d(2024, 12, 3)).unwrap(), 2);
    assert_eq!(bars::daily_combine(&layout).unwrap(), 3);
    assert!(!bars::daily_parts(&layout).exists(), "the batch files stay behind");
    let mut symbols = bars::daily_symbols(&layout, &[]).unwrap();
    symbols.sort();
    assert_eq!(symbols, vec!["AAA".to_owned(), "BBB".to_owned()]);
}

#[test]
fn a_stopped_source_stops_the_job_quietly() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path());
    let source = Arc::new(Recorded {
        bars: vec![bar("AAA", "2024-12-02", 10.0)],
        stopped: true,
        ..Recorded::default()
    });
    let outcome = bars::daily_job(&client(source), &layout, "x0000", "AAA", d(2024, 12, 3));
    assert!(matches!(outcome, Err(IngestError::Stopped)), "{outcome:?}");
    assert!(!bars::daily_parts(&layout).join("x0000.parquet").exists());
}

#[test]
fn a_symbol_that_leaves_the_listing_is_delisted_with_a_date() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path());
    let source = Arc::new(Recorded {
        listing: Mutex::new((vec![asset("AAA"), asset("GONE")], Vec::new())),
        ..Recorded::default()
    });
    let client = client(source.clone());
    meta::refresh_assets(&client, &layout).unwrap();
    assert!(meta::delisted(&layout).unwrap().is_empty());
    // The next listing has GONE among the inactive.
    *source.listing.lock().unwrap() = (vec![asset("AAA")], vec![asset("GONE")]);
    meta::refresh_assets(&client, &layout).unwrap();
    assert_eq!(meta::delisted(&layout).unwrap(), vec!["GONE".to_owned()]);
    let f = norsty_data::pq::read(&layout.meta_file("assets"), None, &[]).unwrap();
    let (symbols, since) = (f.strs("symbol"), f.strs("inactive_since"));
    let gone = symbols.iter().position(|s| s.as_deref() == Some("GONE")).unwrap();
    assert!(since[gone].is_some(), "no delisting date");
    let kept = symbols.iter().position(|s| s.as_deref() == Some("AAA")).unwrap();
    assert!(since[kept].is_none());
}
