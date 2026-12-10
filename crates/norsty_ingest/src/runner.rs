//! The download run: calendar and assets once a day, the backfill planned once, the daily
//! update whenever due, layers asked for from the tray, and the backfill in waves between
//! them. One layer failing does not stop the rest.

use std::collections::BTreeMap;
use std::sync::Arc;

use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};
use serde_json::{Map, Value, json};

use crate::client::DataClient;
use crate::control::Control;
use crate::jobs::JobDb;
use crate::layout::{Calendar, Layout, ny_day};
use crate::{IngestError, bars, corp, meta, news};

pub const LAYERS: [(&str, &str); 4] =
    [("corp", "corporate actions"), ("d1", "daily bars"), ("m1", "5m stocks"), ("news", "news")];

/// Jobs of a layer touch different files, so a wave of them runs at once; the client's
/// pacing keeps the requests under the source's rate limit (16 fills about 180 a minute,
/// 4 used a sixth of it).
const WAVE: usize = 16;

fn label_of(layer: &str) -> &'static str {
    LAYERS.iter().find(|x| x.0 == layer).map_or("", |x| x.1)
}

#[derive(Debug)]
pub struct Runner {
    pub layout: Layout,
    pub control: Arc<Control>,
    pub client: DataClient,
    pub db: JobDb,
    rows: BTreeMap<String, i64>,
    errors: Vec<String>,
    cal: Option<Calendar>,
}

impl Runner {
    pub fn new(layout: Layout, control: Arc<Control>, client: DataClient, db: JobDb) -> Self {
        Self { layout, control, client, db, rows: BTreeMap::new(), errors: Vec::new(), cal: None }
    }

    fn now() -> Timestamp {
        Timestamp::now()
    }

    fn cal(&mut self) -> Result<&Calendar, IngestError> {
        let cal = match self.cal.take() {
            Some(cal) => cal,
            None => Calendar::load(&self.layout)?,
        };
        Ok(self.cal.insert(cal))
    }

    fn add(&mut self, layer: &str, n: usize) {
        *self.rows.entry(layer.to_string()).or_default() += n as i64;
    }

    fn error(&mut self, at: &str, e: &IngestError) {
        let msg: String = format!("{at}: {e}").chars().take(400).collect();
        tracing::error!("{msg}");
        self.control.status(true, &[("error", json!(msg))]);
        self.errors.push(msg);
    }

    fn date_mark(&self, name: &str) -> Option<Date> {
        self.db.mark(name).and_then(|v| v.parse().ok())
    }

    fn today() -> Date {
        ny_day(Self::now())
    }

    // setup --------------------------------------------------------------------------

    /// Calendar and assets, once a day.
    pub fn refresh_meta(&mut self) -> Result<(), IngestError> {
        let today = Self::today().to_string();
        if self.db.mark("meta").as_deref() == Some(today.as_str())
            && self.layout.meta_file("calendar").exists()
        {
            return Ok(());
        }
        self.control
            .status(true, &[("layer", json!("meta")), ("task", json!("calendar and assets"))]);
        meta::refresh_calendar(&self.client, &self.layout)?;
        meta::refresh_assets(&self.client, &self.layout)?;
        self.cal = None;
        self.db.set_mark("meta", &today);
        Ok(())
    }

    /// First run: fixes the cutoff day and lays out every backfill job.
    pub fn plan(&mut self) -> Result<(), IngestError> {
        if self.db.mark("planned").is_some() {
            return Ok(());
        }
        let now = Self::now();
        let cutoff = self
            .cal()?
            .last_closed(now)
            .ok_or_else(|| IngestError::Other("the calendar has no closed trading day".into()))?;
        if !self.layout.meta_file("universe").exists() {
            // A first run has no universe yet: the daily bars of every listed symbol decide it.
            let p = self.layout.meta_file("assets");
            let f = norsty_data::pq::read(&p, Some(&["symbol", "status", "tradable"]), &[])?;
            let (s, st) = (f.strs("symbol"), f.strs("status"));
            let all: Vec<String> = (0..f.len())
                .filter(|&i| {
                    st[i].as_deref() == Some("active") && crate::write::flag(&f, "tradable", i)
                })
                .filter_map(|i| s[i].clone())
                .collect();
            bars::plan_daily(&self.db, &all);
        }
        let universe = if self.layout.meta_file("universe").exists() {
            meta::universe(&self.layout)?
        } else {
            vec![]
        };
        self.db.plan("corp", [("all".to_string(), "all".to_string())]);
        bars::plan_daily(&self.db, &bars::daily_symbols(&self.layout, &universe)?);
        bars::plan_delisted(&self.db, &meta::delisted(&self.layout)?);
        bars::plan_minutes(&self.db, &universe, cutoff);
        news::plan(&self.db, cutoff);
        for name in ["cutoff", "update", "d1", "m1", "news"] {
            self.db.set_mark(name, &cutoff.to_string());
        }
        self.db.set_mark("planned", "1");
        tracing::info!("planned the backfill up to {cutoff}");
        Ok(())
    }

    // daily update -------------------------------------------------------------------

    fn update_due(&mut self) -> Result<Option<Date>, IngestError> {
        let now = Self::now();
        let mark = self.date_mark("update");
        let last = self.cal()?.last_closed(now);
        Ok(match (last, mark) {
            (Some(l), Some(m)) if l > m => Some(l),
            _ => None,
        })
    }

    /// Brings every layer from its watermark up to `last` (a closed trading day).
    fn update(&mut self, last: Date) -> Result<(), IngestError> {
        tracing::info!("daily update up to {last}");
        for name in ["corp", "d1", "m1", "news", "universe"] {
            let r = match name {
                "corp" => self.step_corp(),
                "d1" => self.step_daily(last),
                "m1" => self.step_minutes(last),
                "news" => self.step_news(last),
                _ => self.step_universe(),
            };
            match r {
                Err(IngestError::Stopped) => return Err(IngestError::Stopped),
                Err(e) => self.error(&format!("update {name}"), &e),
                Ok(()) => {}
            }
        }
        self.db.set_mark("update", &last.to_string());
        Ok(())
    }

    fn step_corp(&mut self) -> Result<(), IngestError> {
        if self.db.complete("corp") {
            self.control
                .status(true, &[("layer", json!("corp")), ("task", json!("corporate actions"))]);
            let (s, d) = corp::tail(&self.client, &self.layout, Self::today())?;
            self.add("corp", s + d);
        }
        Ok(())
    }

    fn step_daily(&mut self, last: Date) -> Result<(), IngestError> {
        if !self.db.complete("d1") {
            return Ok(());
        }
        let mark = self.date_mark("d1").unwrap_or(last);
        let weekly = self.date_mark("verify");
        let lookback = if weekly.is_none_or(|w| w.until(last).map_or(true, |s| s.get_days() >= 7)) {
            30
        } else {
            5
        };
        let days: Vec<Date> = self.cal()?.days.iter().copied().filter(|x| *x <= mark).collect();
        let start = days.get(days.len().saturating_sub(lookback)).copied().unwrap_or(mark);
        self.control.status(
            true,
            &[("layer", json!("d1")), ("task", json!(format!("daily bars {start}..{last}")))],
        );
        // Delisted symbols have no new bars: the tail skips them.
        let gone: std::collections::HashSet<String> =
            meta::delisted(&self.layout)?.into_iter().collect();
        let syms: Vec<String> = bars::daily_symbols(&self.layout, &meta::universe(&self.layout)?)?
            .into_iter()
            .filter(|s| !gone.contains(s))
            .collect();
        let n = bars::daily_tail(&self.client, &self.layout, &syms, start, last)?;
        self.add("d1", n);
        self.db.set_mark("d1", &last.to_string());
        if lookback == 30 {
            self.db.set_mark("verify", &last.to_string());
        }
        Ok(())
    }

    fn step_minutes(&mut self, last: Date) -> Result<(), IngestError> {
        let mark = self.date_mark("m1").unwrap_or(last);
        let days = self.cal()?.between(mark.checked_add(1.day()).unwrap_or(mark), last);
        if days.is_empty() {
            return Ok(());
        }
        let syms = meta::universe(&self.layout)?;
        let cal = self.cal()?.clone();
        let label = format!("1m tail {}..{last}", days[0]);
        let control = self.control.clone();
        let n = bars::minute_tail(&self.client, &self.layout, &cal, &syms, &days, &|i, t| {
            control.task("m1", &label, i, t)
        })?;
        self.add("m1", n);
        self.db.set_mark("m1", &last.to_string());
        Ok(())
    }

    fn step_news(&mut self, last: Date) -> Result<(), IngestError> {
        let mark = self.date_mark("news").unwrap_or(last);
        self.control.status(
            true,
            &[("layer", json!("news")), ("task", json!(format!("news since {mark}")))],
        );
        let n = news::tail(&self.client, &self.layout, mark, Self::now())?;
        self.add("news", n);
        self.db.set_mark("news", &last.to_string());
        Ok(())
    }

    fn step_universe(&self) -> Result<(), IngestError> {
        if !self.db.complete("d1") {
            return Ok(());
        }
        let n = meta::recompute_universe(&self.layout)?;
        if let Some(cutoff) = self.date_mark("cutoff") {
            let added = bars::plan_minutes(&self.db, &meta::universe(&self.layout)?, cutoff);
            if added > 0 {
                tracing::info!("universe now {n} symbols, {added} new intraday jobs");
            }
        }
        Ok(())
    }

    /// The update, whenever it is due; and layers asked for.
    fn daily_tasks(&mut self) -> Result<(), IngestError> {
        if let Some(last) = self.update_due()? {
            self.update(last)?;
        }
        self.refresh_requested()
    }

    /// Layers someone asked to refresh from the tray: up to the latest closed day.
    fn refresh_requested(&mut self) -> Result<(), IngestError> {
        let now = Self::now();
        let Some(last) = self.cal()?.last_closed(now) else { return Ok(()) };
        for layer in self.control.take_refresh() {
            let r = match layer.as_str() {
                "daily" => self.step_daily(last),
                "m1" => self.step_minutes(last),
                "news" => self.step_news(last),
                _ => continue,
            };
            match r {
                Err(IngestError::Stopped) => return Err(IngestError::Stopped),
                Err(e) => self.error(&format!("refresh {layer}"), &e),
                Ok(()) => {}
            }
        }
        Ok(())
    }

    // backfill -----------------------------------------------------------------------

    fn job(
        &self,
        cal: &Calendar,
        cutoff: Date,
        layer: &str,
        item: &str,
        period: &str,
    ) -> Result<usize, IngestError> {
        let today = ny_day(Timestamp::now());
        match layer {
            "corp" => corp::backfill(&self.client, &self.layout, today).map(|(s, d)| s + d),
            "d1" => bars::daily_job(&self.client, &self.layout, item, period, cutoff),
            "m1" => bars::minute_job(
                &self.client,
                &self.layout,
                cal,
                item,
                period.parse().unwrap_or(2016),
                cutoff,
            ),
            "news" => news::month_job(&self.client, &self.layout, item, cutoff),
            _ => Err(IngestError::Other(format!("unknown layer {layer}"))),
        }
    }

    pub fn backfill(&mut self) -> Result<(), IngestError> {
        let Some(cutoff) = self.date_mark("cutoff") else { return Ok(()) };
        self.cal()?;
        // News before the 5m bars: the news is smaller and wanted sooner (plan P7.8).
        for layer in ["corp", "d1", "news", "m1"] {
            let pending = self.db.pending(layer);
            let total: i64 = self.db.counts(layer).values().sum();
            let mut done = total - pending.len() as i64;
            let width = if ["m1", "news"].contains(&layer) { WAVE } else { 1 };
            for wave in pending.chunks(width) {
                self.daily_tasks()?;
                let (_, item, period) = &wave[0];
                let label = if ["all", "month"].contains(&period.as_str()) || period.contains(',') {
                    format!("{} {item}", label_of(layer))
                } else {
                    format!("{} {item} {period}", label_of(layer))
                };
                self.control.task(layer, &label, done, total);
                let cal = self.cal()?.clone();
                let results: Vec<Result<usize, IngestError>> = std::thread::scope(|s| {
                    let hs: Vec<_> = wave
                        .iter()
                        .map(|(_, i, p)| s.spawn(|| self.job(&cal, cutoff, layer, i, p)))
                        .collect();
                    hs.into_iter()
                        .map(|h| {
                            h.join().unwrap_or_else(|_| {
                                Err(IngestError::Other("the job panicked".into()))
                            })
                        })
                        .collect()
                });
                let mut stopped = false;
                for ((key, _, _), res) in wave.iter().zip(results) {
                    match res {
                        Err(IngestError::Stopped) => stopped = true,
                        Err(e) => {
                            self.db.fail(key, &e.to_string());
                            self.error(key, &e);
                        }
                        Ok(n) => {
                            self.db.done(key, n as i64);
                            self.add(layer, n);
                            done += 1;
                        }
                    }
                }
                if stopped {
                    return Err(IngestError::Stopped);
                }
            }
            if layer == "d1" && self.db.complete("d1") {
                let n = bars::daily_combine(&self.layout)?;
                if n > 0 {
                    self.rows.insert("daily.parquet".into(), n as i64);
                }
                meta::recompute_universe(&self.layout)?;
                let universe = meta::universe(&self.layout)?;
                bars::plan_minutes(&self.db, &universe, cutoff);
            }
        }
        Ok(())
    }

    // whole run ----------------------------------------------------------------------

    pub fn run(&mut self, backfill: bool) -> String {
        self.control.begin();
        let r = (|| -> Result<(), IngestError> {
            self.refresh_meta()?;
            self.plan()?;
            self.daily_tasks()?;
            if backfill {
                self.backfill()?;
                self.daily_tasks()?;
            }
            Ok(())
        })();
        let state = match r {
            Ok(()) if self.errors.is_empty() => "idle",
            Ok(()) => "error",
            Err(IngestError::Stopped) => "stopped",
            Err(e) => {
                self.error("run", &e);
                "error"
            }
        };
        let layers: Map<String, Value> =
            LAYERS.iter().map(|(k, _)| ((*k).to_string(), json!(self.db.counts(k)))).collect();
        let mut summary = Map::new();
        summary.insert(
            "errors".into(),
            json!(self.errors[self.errors.len().saturating_sub(5)..].to_vec()),
        );
        summary.insert("rows".into(), json!(self.rows));
        self.control.finish(state, summary);
        let report = json!({"state": state, "rows": self.rows, "errors": self.errors, "requests": self.client.requests(), "layers": layers});
        crate::report::write(&self.layout.logs(), &report);
        if state == "error" {
            notify(&format!(
                "Data update failed: {}",
                self.errors
                    .last()
                    .map(|e| e.chars().take(120).collect::<String>())
                    .unwrap_or_default()
            ));
        }
        state.to_string()
    }
}

/// A macOS notification; the text is ours (no network content), quoted for AppleScript.
pub fn notify(msg: &str) {
    let safe = msg.replace('\\', "\\\\").replace('"', "\\\"");
    let shown = std::process::Command::new("osascript")
        .arg("-e")
        .arg(format!("display notification \"{safe}\" with title \"Norsty\""))
        .output();
    if let Err(e) = shown {
        tracing::debug!(error = %e, "the notification was not shown");
    }
}
