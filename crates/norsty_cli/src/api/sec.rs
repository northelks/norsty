//! SEC EDGAR: a company's profile and its filing list, kept as SEC sent them.

use std::{path::PathBuf, time::Duration};

use anyhow::{Context as _, bail};
use norsty_proto::data::{Company, Filing};
use serde_json::{Value, json};

use crate::api::{
    Api,
    data::{Refresh, age, read_json},
};

/// Why SEC is not asked: it wants automated clients to name themselves with an address.
const NO_USER_AGENT: &str =
    "set NORSTY_SEC_USER_AGENT in .env, e.g. 'Norsty research you@example.com'";

/// SEC asks for at most ten requests a second.
const GAP: Duration = Duration::from_millis(150);

const HALF_DAY: u64 = 12 * 3600;
const WEEK: u64 = 7 * 86_400;

fn strings(value: &Value) -> Option<Vec<String>> {
    Some(value.as_array()?.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

/// The filings of SEC's submissions, newest first: it sends them as columns.
fn filings(submissions: &Value, cik: i64) -> Vec<Filing> {
    let recent = &submissions["filings"]["recent"];
    let cell = |name: &str, i: usize| recent[name][i].as_str().unwrap_or_default().to_owned();
    (0..recent["form"].as_array().map_or(0, Vec::len))
        .map(|i| {
            let folder = cell("accessionNumber", i).replace('-', "");
            let document = cell("primaryDocument", i);
            Filing {
                form: cell("form", i),
                filed: cell("filingDate", i),
                description: text(&recent["primaryDocDescription"][i]),
                url: format!("https://www.sec.gov/Archives/edgar/data/{cik}/{folder}/{document}"),
            }
        })
        .collect()
}

impl Api {
    pub(crate) fn filings(&self) -> PathBuf {
        self.data().join("lab").join("edgar")
    }

    /// A GET of SEC, retried when it is busy.
    fn sec_get(&self, url: &str) -> anyhow::Result<String> {
        let user_agent = self.settings().sec_user_agent.trim();
        if !user_agent.contains('@') {
            bail!(NO_USER_AGENT);
        }
        norsty_alpaca::tls();
        let http = reqwest::blocking::Client::builder()
            .user_agent(user_agent)
            .timeout(Duration::from_secs(60))
            .build()?;
        let mut busy = String::new();
        for wait in [0, 1, 2, 4] {
            std::thread::sleep(GAP + Duration::from_secs(wait));
            busy = match http.get(url).send() {
                Ok(answer) => {
                    let status = answer.status();
                    if status.is_success() {
                        return Ok(answer.text()?);
                    }
                    if !status.is_server_error() && status.as_u16() != 429 {
                        bail!("HTTP {status} from {url}");
                    }
                    format!("HTTP {status}")
                }
                Err(e) => e.to_string(),
            };
        }
        bail!("{busy} from {url}")
    }

    /// A company's number at SEC, from its list of tickers.
    fn cik(&self, symbol: &str) -> anyhow::Result<i64> {
        let path = self.filings().join("company_tickers.json");
        if age(&path).is_none_or(|age| age > WEEK) {
            let body = self.sec_get("https://www.sec.gov/files/company_tickers.json")?;
            std::fs::create_dir_all(self.filings())?;
            std::fs::write(&path, body)?;
        }
        let list = read_json(&path).unwrap_or_default();
        let ticker = symbol.replace('.', "-");
        list.as_object()
            .into_iter()
            .flat_map(|companies| companies.values())
            .find(|c| c["ticker"].as_str().is_some_and(|t| t.eq_ignore_ascii_case(&ticker)))
            .and_then(|c| c["cik_str"].as_i64())
            .with_context(|| format!("{symbol} has no CIK at SEC (a fund, or not a US filer)"))
    }

    /// SEC's submissions of a company: its profile and its filing list.
    fn submissions(&self, symbol: &str, refresh: Refresh) -> anyhow::Result<Value> {
        let path = self.filings().join(symbol).join("submissions.json");
        // The demo carries its SEC data and asks no one.
        if self.is_demo() {
            return read_json(&path).with_context(|| format!("{symbol}: no SEC data in the demo"));
        }
        if refresh == Refresh::IfStale
            && age(&path).is_some_and(|age| age < HALF_DAY)
            && let Some(stored) = read_json(&path)
        {
            return Ok(stored);
        }
        let cik = self.cik(symbol)?;
        let body = self.sec_get(&format!("https://data.sec.gov/submissions/CIK{cik:010}.json"))?;
        let parsed = serde_json::from_str(&body)?;
        std::fs::create_dir_all(self.filings().join(symbol))?;
        std::fs::write(&path, &body)?;
        Ok(parsed)
    }

    /// The SEC profile and the recent filings, fetched when missing or stale.
    pub fn company(&self, symbol: &str, refresh: Refresh) -> anyhow::Result<Company> {
        const REPORTS: [&str; 6] = ["10-K", "10-Q", "20-F", "40-F", "10-K/A", "10-Q/A"];
        let sub = self.submissions(symbol, refresh)?;
        let cik = sub["cik"].as_str().and_then(|c| c.parse().ok()).unwrap_or(0);
        let mut filings = filings(&sub, cik);
        let reports = filings.iter().filter(|f| REPORTS.contains(&f.form.as_str()));
        let last_report = reports.map(|f| f.filed.clone()).max();
        filings.truncate(40);
        let address = &sub["addresses"]["business"];
        let line = |name: &str| address[name].as_str().unwrap_or_default();
        Ok(Company {
            symbol: symbol.to_owned(),
            name: text(&sub["name"]),
            cik,
            sic: text(&sub["sic"]),
            industry: text(&sub["sicDescription"]),
            exchanges: strings(&sub["exchanges"]),
            tickers: strings(&sub["tickers"]),
            state: text(&sub["stateOfIncorporation"]),
            fiscal_year_end: text(&sub["fiscalYearEnd"]),
            website: text(&sub["website"]),
            phone: text(&sub["phone"]),
            category: text(&sub["category"]),
            address: format!(
                "{}, {}, {} {}",
                line("street1"),
                line("city"),
                line("stateOrCountry"),
                line("zipCode")
            ),
            last_report,
            filings,
            fetched: age(&self.filings().join(symbol).join("submissions.json")),
        })
    }

    /// Copies the SEC data of the demo's stocks into the demo store at `dir`, cut to what the
    /// Company window reads (a maintainer's step, with a real store's settings). SEC data is
    /// public domain.
    pub fn demo_sec(&self, dir: &str) -> anyhow::Result<Value> {
        let dir = PathBuf::from(dir);
        anyhow::ensure!(norsty_data::demo::is_demo(&dir), "{} is no demo store", dir.display());
        anyhow::ensure!(!self.is_demo(), "fetch with a real store's settings");
        let stocks = norsty_data::demo::stocks();
        for symbol in &stocks {
            let mut sub = self.submissions(symbol, Refresh::IfStale)?;
            if let Some(recent) = sub["filings"]["recent"].as_object_mut() {
                recent.values_mut().filter_map(Value::as_array_mut).for_each(|c| c.truncate(60));
            }
            if let Some(filings) = sub["filings"].as_object_mut() {
                filings.remove("files");
            }
            let folder = dir.join("lab").join("edgar").join(symbol);
            std::fs::create_dir_all(&folder)?;
            std::fs::write(folder.join("submissions.json"), serde_json::to_vec(&sub)?)?;
        }
        Ok(json!({ "dir": dir, "companies": stocks.len() }))
    }
}
