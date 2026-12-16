//! The bulk download's endpoint for Alpaca: `norsty_ingest` names no broker, so
//! the hosts, the signed headers, the pace and the bars' paths, parameters and paging come
//! from here.

use serde_json::Value;

use norsty_ingest::client::Endpoint;
use norsty_ingest::source::{
    AssetRow, BarRow, CalendarDay, DividendRow, Fetch, FetchError, MarketDownload, NewsRow,
    SplitRow,
};

/// Alpaca's market data in bulk: `/v2/stocks/bars` (many symbols a request, raw prices),
/// `/v1beta1/news` (Benzinga, full text), `/v2/calendar` and `/v2/assets` on the trading
/// host, every list followed by `next_page_token`.
#[derive(Debug, Clone)]
pub struct AlpacaBars {
    pub data_url: String,
    pub trading_url: String,
}

/// Every page of `url`, handing each to `f`.
fn pages(
    http: &dyn Fetch,
    url: &str,
    params: &[(&str, String)],
    mut f: impl FnMut(&Value),
) -> Result<(), FetchError> {
    let mut p: Vec<(&str, String)> = params.to_vec();
    loop {
        let page = http.get(url, &p)?;
        if !page.is_object() {
            return Err(FetchError::Failed(format!("{url}: unexpected answer")));
        }
        f(&page);
        let Some(tok) = page["next_page_token"].as_str().filter(|t| !t.is_empty()) else {
            return Ok(());
        };
        p.retain(|(k, _)| *k != "page_token");
        p.push(("page_token", tok.to_string()));
    }
}

/// Alpaca's `{"SYM": [{"t", "o", ...}]}`.
fn rows_of(bars: &Value, out: &mut Vec<BarRow>) {
    for (sym, rows) in bars.as_object().into_iter().flatten() {
        for b in rows.as_array().into_iter().flatten() {
            let f = |k: &str| b[k].as_f64().unwrap_or(0.0);
            out.push(BarRow {
                symbol: sym.clone(),
                t: b["t"].as_str().unwrap_or("").to_string(),
                o: f("o"),
                h: f("h"),
                l: f("l"),
                c: f("c"),
                v: f("v"),
                n: b["n"].as_i64(),
                vw: b["vw"].as_f64(),
            });
        }
    }
}

impl MarketDownload for AlpacaBars {
    fn name(&self) -> &str {
        "alpaca"
    }

    fn bar_rows(
        &self,
        http: &dyn Fetch,
        symbols: &[String],
        tf: &str,
        start: &str,
        end: &str,
        feed: &str,
    ) -> Result<Vec<BarRow>, FetchError> {
        let timeframe = match tf {
            "1d" => "1Day",
            "1m" => "1Min",
            other => other,
        };
        let url = format!("{}/v2/stocks/bars", self.data_url.trim_end_matches('/'));
        let params: Vec<(&str, String)> = vec![
            ("symbols", symbols.join(",")),
            ("timeframe", timeframe.to_string()),
            ("start", start.to_string()),
            ("end", end.to_string()),
            ("feed", feed.to_string()),
            ("adjustment", "raw".to_string()),
            ("limit", "10000".to_string()),
        ];
        let mut out = Vec::new();
        pages(http, &url, &params, |p| rows_of(&p["bars"], &mut out))?;
        Ok(out)
    }

    fn news_rows(
        &self,
        http: &dyn Fetch,
        start: &str,
        end: &str,
    ) -> Result<Vec<NewsRow>, FetchError> {
        let url = format!("{}/v1beta1/news", self.data_url.trim_end_matches('/'));
        let params = vec![
            ("start", start.to_string()),
            ("end", end.to_string()),
            ("limit", "50".to_string()),
            ("sort", "asc".to_string()),
            ("include_content", "true".to_string()),
        ];
        let mut out = Vec::new();
        pages(http, &url, &params, |p| {
            for n in p["news"].as_array().into_iter().flatten() {
                let s = |k: &str| n[k].as_str().unwrap_or("").to_string();
                let Some(id) =
                    n["id"].as_i64().or_else(|| n["id"].as_str().and_then(|x| x.parse().ok()))
                else {
                    continue;
                };
                out.push(NewsRow {
                    id,
                    created_at: s("created_at"),
                    updated_at: n["updated_at"].as_str().map(String::from),
                    headline: s("headline"),
                    summary: s("summary"),
                    content: s("content"),
                    author: s("author"),
                    source: s("source"),
                    url: s("url"),
                    symbols: n["symbols"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect(),
                });
            }
        })?;
        Ok(out)
    }

    fn calendar(
        &self,
        http: &dyn Fetch,
        start: &str,
        end: &str,
    ) -> Result<Vec<CalendarDay>, FetchError> {
        let url = format!("{}/v2/calendar", self.trading_url.trim_end_matches('/'));
        let rows = http.get(&url, &[("start", start.to_string()), ("end", end.to_string())])?;
        Ok(rows
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| {
                let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
                CalendarDay {
                    date: s("date"),
                    open: s("open"),
                    close: s("close"),
                    session_open: s("session_open"),
                    session_close: s("session_close"),
                }
            })
            .collect())
    }

    fn assets(&self, http: &dyn Fetch, active: bool) -> Result<Vec<AssetRow>, FetchError> {
        let url = format!("{}/v2/assets", self.trading_url.trim_end_matches('/'));
        let status = if active { "active" } else { "inactive" };
        let list = http.get(
            &url,
            &[("status", status.to_string()), ("asset_class", "us_equity".to_string())],
        )?;
        Ok(list
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| {
                let b = |k: &str| r[k].as_bool().unwrap_or(false);
                AssetRow {
                    symbol: r["symbol"].as_str().unwrap_or("").to_string(),
                    name: r["name"].as_str().unwrap_or("").to_string(),
                    exchange: r["exchange"].as_str().unwrap_or("").to_string(),
                    tradable: b("tradable"),
                    fractionable: b("fractionable"),
                    shortable: b("shortable"),
                    easy_to_borrow: b("easy_to_borrow"),
                    marginable: b("marginable"),
                    has_options: r["attributes"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|x| x == "has_options")),
                }
            })
            .collect())
    }

    fn corporate_actions(
        &self,
        http: &dyn Fetch,
        start: &str,
        end: &str,
    ) -> Result<(Vec<SplitRow>, Vec<DividendRow>), FetchError> {
        let url = format!("{}/v1/corporate-actions", self.data_url.trim_end_matches('/'));
        let params = vec![
            ("types", "forward_split,reverse_split,cash_dividend".to_string()),
            ("start", start.to_string()),
            ("end", end.to_string()),
            ("limit", "1000".to_string()),
        ];
        let (mut splits, mut dividends) = (Vec::new(), Vec::new());
        let num = |v: &Value| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()));
        pages(http, &url, &params, |page| {
            let ca = &page["corporate_actions"];
            for kind in ["forward_splits", "reverse_splits"] {
                for r in ca[kind].as_array().into_iter().flatten() {
                    let (old, new) =
                        (num(&r["old_rate"]).unwrap_or(0.0), num(&r["new_rate"]).unwrap_or(0.0));
                    if let Some(ex) = r["ex_date"].as_str().filter(|_| old > 0.0 && new > 0.0) {
                        splits.push(SplitRow {
                            symbol: r["symbol"].as_str().unwrap_or("").to_string(),
                            ex_date: ex.to_string(),
                            ratio: new / old,
                        });
                    }
                }
            }
            for r in ca["cash_dividends"].as_array().into_iter().flatten() {
                if let (Some(ex), Some(rate)) = (r["ex_date"].as_str(), num(&r["rate"])) {
                    dividends.push(DividendRow {
                        symbol: r["symbol"].as_str().unwrap_or("").to_string(),
                        ex_date: ex.to_string(),
                        rate,
                        special: r["special"].as_bool().unwrap_or(false),
                        payable_date: r["payable_date"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .map(String::from),
                    });
                }
            }
        })?;
        Ok((splits, dividends))
    }
}

/// The live keys as headers (read only: market data and the asset list; the download sends
/// GET requests only), the data and trading hosts and the pace of the settings.
pub fn endpoint(s: &norsty_core::config::Settings) -> Result<Endpoint, String> {
    let Some((key, secret)) = s.alpaca_keys() else {
        return Err("Alpaca keys are not set (APCA_API_KEY_ID, APCA_API_SECRET_KEY)".into());
    };
    let (key, secret) = (key.as_str(), secret.as_str());
    let value = |v: &str| reqwest::header::HeaderValue::from_str(v).map_err(|e| e.to_string());
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("APCA-API-KEY-ID", value(key)?);
    let mut secret = value(secret)?;
    secret.set_sensitive(true);
    headers.insert("APCA-API-SECRET-KEY", secret);
    Ok(Endpoint {
        bars: std::sync::Arc::new(AlpacaBars {
            data_url: s.alpaca_data_url.clone(),
            trading_url: s.alpaca_keys_trading_url().to_string(),
        }),
        data_url: s.alpaca_data_url.clone(),
        headers,
        rpm: s.data_rpm,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Answers recorded by the page token asked for; remembers every request.
    struct Recorded {
        pages: Vec<(Option<&'static str>, Value)>,
        asked: Mutex<Vec<(String, Vec<(String, String)>)>>,
    }

    impl Fetch for Recorded {
        fn get(&self, url: &str, params: &[(&str, String)]) -> Result<Value, FetchError> {
            let params: Vec<(String, String)> =
                params.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
            let token = params.iter().find(|(k, _)| k == "page_token").map(|(_, v)| v.clone());
            self.asked.lock().unwrap().push((url.to_owned(), params));
            self.pages
                .iter()
                .find(|(t, _)| t.map(str::to_owned) == token)
                .map(|(_, page)| page.clone())
                .ok_or_else(|| FetchError::Failed("no such page".into()))
        }
    }

    fn source() -> AlpacaBars {
        AlpacaBars {
            data_url: "https://data.test/".into(),
            trading_url: "https://trade.test".into(),
        }
    }

    /// Bars of two pages, raw, many symbols a request, the page token followed to the end.
    #[test]
    fn bars_follow_the_page_token() {
        let bar = |t: &str, c: f64| serde_json::json!({"t": t, "o": c, "h": c, "l": c, "c": c, "v": 10.0, "n": 3, "vw": c});
        let http = Recorded {
            pages: vec![
                (
                    None,
                    serde_json::json!({"bars": {"AAPL": [bar("2024-01-02T05:00:00Z", 1.0)], "MSFT": [bar("2024-01-02T05:00:00Z", 2.0)]}, "next_page_token": "p2"}),
                ),
                (
                    Some("p2"),
                    serde_json::json!({"bars": {"AAPL": [bar("2024-01-03T05:00:00Z", 3.0)]}, "next_page_token": null}),
                ),
            ],
            asked: Mutex::new(Vec::new()),
        };
        let symbols = vec!["AAPL".to_owned(), "MSFT".to_owned()];
        let rows =
            source().bar_rows(&http, &symbols, "1d", "2024-01-01", "2024-01-31", "iex").unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows.iter().filter(|r| r.symbol == "AAPL").count(), 2);
        assert_eq!(rows[0].n, Some(3));
        let asked = http.asked.lock().unwrap();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0].0, "https://data.test/v2/stocks/bars");
        let param =
            |i: usize, k: &str| asked[i].1.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        assert_eq!(param(0, "symbols").as_deref(), Some("AAPL,MSFT"));
        assert_eq!(param(0, "timeframe").as_deref(), Some("1Day"));
        assert_eq!(param(0, "adjustment").as_deref(), Some("raw"));
        assert_eq!(param(1, "page_token").as_deref(), Some("p2"));
    }

    /// An answer that is not an object is an error, not an empty download.
    #[test]
    fn a_strange_answer_is_an_error() {
        let http = Recorded {
            pages: vec![(None, serde_json::json!([1, 2]))],
            asked: Mutex::new(Vec::new()),
        };
        assert!(source().bar_rows(&http, &["AAPL".to_owned()], "1m", "a", "b", "iex").is_err());
    }

    /// No keys, no endpoint.
    #[test]
    fn the_endpoint_needs_keys() {
        let empty = || secrecy::SecretString::from(String::new());
        let mut settings = norsty_core::config::Settings::load();
        settings.alpaca_key_id = empty();
        settings.alpaca_secret = empty();
        settings.alpaca_paper_key_id = empty();
        settings.alpaca_paper_secret = empty();
        assert!(endpoint(&settings).is_err());
    }
}
