//! Chapters 11 and 12 on synthetic closes.

use norsty_pnf::patterns::{Rules, Side};
use norsty_pnf::reading::read;
use norsty_pnf::scan::{List, ScanRules, classify};
use norsty_pnf::trendlines::Trend;
use norsty_pnf::{Chart, Kind, Method, ScaleKind, Series, build};

fn chart(closes: &[f64], box_size: f64) -> Chart {
    let s = Series { close: closes, high: None, low: None, open: None };
    build(s, box_size, 3, Method::Close, ScaleKind::Fixed).unwrap()
}

/// Down to 10, a 45° rise, then a fresh double-top buy: X breaks 19 at 20 and stops at 21.
const FRESH_BUY: [f64; 9] = [20.0, 10.0, 15.0, 12.0, 17.0, 14.0, 19.0, 16.0, 21.0];

#[test]
fn reading_follows_the_books_order() {
    let r = read(&chart(&FRESH_BUY, 1.0), &Rules::default());
    assert_eq!(r.bar, 8);
    assert_eq!(r.trend.map(|l| l.trend), Some(Trend::Bull));
    assert_eq!(r.side(), Some(Side::Buy));
    let current = r.column.unwrap();
    assert_eq!((current.kind, current.edge, current.beyond_previous), (Kind::X, 21, true));
    assert!(!r.events.is_empty());
}

#[test]
fn a_fresh_buy_with_trend_and_short_confirmation_is_a_buy() {
    let medium = read(&chart(&FRESH_BUY, 1.0), &Rules::default());
    // Half the box: the same closes, the last column of Xs above the previous.
    let short = read(&chart(&FRESH_BUY, 0.5), &Rules::default());
    let v = classify(&medium, &short, None, &ScanRules::default());
    assert_eq!(v.list, List::Buy);
    assert_eq!(v.side, Some(Side::Buy));
}

#[test]
fn a_correcting_short_chart_puts_it_on_the_watchlist() {
    let medium = read(&chart(&FRESH_BUY, 1.0), &Rules::default());
    let mut closes = FRESH_BUY.to_vec();
    closes.push(19.4);
    let short = read(&chart(&closes, 0.5), &Rules::default());
    let v = classify(&medium, &short, None, &ScanRules::default());
    assert_eq!(v.list, List::BuyWatch);
}

#[test]
fn an_old_signal_is_not_fresh() {
    let mut closes = FRESH_BUY.to_vec();
    closes.push(26.0);
    let medium = read(&chart(&closes, 1.0), &Rules::default());
    let short = read(&chart(&closes, 0.5), &Rules::default());
    let v = classify(&medium, &short, None, &ScanRules::default());
    assert_eq!((v.list, v.side), (List::Neither, Some(Side::Buy)));
}

#[test]
fn relative_strength_side_is_reported() {
    let medium = read(&chart(&FRESH_BUY, 1.0), &Rules::default());
    let rs = read(&chart(&[20.0, 15.0, 18.0, 14.0], 1.0), &Rules::default());
    let v = classify(&medium, &medium, Some(&rs), &ScanRules::default());
    assert_eq!(v.relative_strength, Some(Side::Sell));
}
