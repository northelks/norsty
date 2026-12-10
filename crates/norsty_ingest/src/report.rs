//! The run report: `logs/report-<stamp>.json`, `report-latest.json` and a small HTML page
//! opened from the tray. Error texts come partly from the network (Alpaca answers), so
//! everything in the page is escaped.

use std::path::Path;

use serde_json::Value;

const LAYER_NAMES: [(&str, &str); 4] =
    [("corp", "Splits and dividends"), ("d1", "Daily bars"), ("m1", "1m stocks"), ("news", "News")];

const STYLE: &str = ":root{--bg:#f6f6f4;--fg:#1c1c1e;--mute:#6e6e73;--line:#dcdcd8;--bar:#e6e6e2;--ok:#2f9e5a;--err:#c4372f;--acc:#b8862b}
@media (prefers-color-scheme:dark){:root{--bg:#0b0d12;--fg:#e8e8ea;--mute:#8e8e93;--line:#23262e;--bar:#1b1e25;--ok:#4cc27a;--err:#ff6b5e;--acc:#d9a441}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:14px/1.5 -apple-system,BlinkMacSystemFont,\"SF Pro Text\",sans-serif}
main{max-width:760px;margin:0 auto;padding:32px 16px}h1{font-size:22px;margin:0 0 4px}h2{font-size:15px;margin:28px 0 10px}
.sub{color:var(--mute)}.state{font-weight:600}.state.error{color:var(--err)}.state.done{color:var(--ok)}table{width:100%;border-collapse:collapse}
td,th{padding:7px 0;border-bottom:1px solid var(--line);text-align:left;vertical-align:middle}th{color:var(--mute);font-weight:500;font-size:12px}
td.n{text-align:right;font-variant-numeric:tabular-nums;white-space:nowrap;padding-left:12px}
.track{height:6px;background:var(--bar);border-radius:3px;overflow:hidden;min-width:80px}.fill{height:100%;background:var(--acc)}.fill.full{background:var(--ok)}
pre{white-space:pre-wrap;word-break:break-word;background:var(--bar);padding:10px;border-radius:6px;font-size:12px;margin:6px 0}";

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

fn n(v: &Value) -> String {
    match v.as_i64() {
        Some(x) => {
            let s = x.abs().to_string();
            let mut out = String::new();
            for (i, c) in s.chars().enumerate() {
                if i > 0 && (s.len() - i) % 3 == 0 {
                    out.push(' ');
                }
                out.push(c);
            }
            if x < 0 { format!("-{out}") } else { out }
        }
        None => esc(&v.as_str().map_or_else(|| v.to_string(), String::from)),
    }
}

pub fn render(report: &Value, stamp: &str, verify: Option<&Value>) -> String {
    let state = report["state"].as_str().unwrap_or("?");
    let mut rows = String::new();
    for (key, counts) in report["layers"].as_object().into_iter().flatten() {
        let c = |k: &str| counts[k].as_i64().unwrap_or(0);
        let done = c("done") + c("empty") + c("skip");
        let total: i64 =
            counts.as_object().into_iter().flatten().map(|(_, v)| v.as_i64().unwrap_or(0)).sum();
        let share = if total > 0 { done as f64 / total as f64 } else { 0.0 };
        let full = if total > 0 && done == total { " full" } else { "" };
        let name = LAYER_NAMES.iter().find(|x| x.0 == key).map_or(key.as_str(), |x| x.1);
        let err = if c("error") > 0 { c("error").to_string() } else { String::new() };
        rows.push_str(&format!(
            "<tr><td>{}</td><td style=\"width:40%\"><div class=\"track\"><div class=\"fill{full}\" style=\"width:{:.1}%\"></div></div></td><td class=\"n\">{} / {}</td><td class=\"n\">{err}</td></tr>",
            esc(name), share * 100.0, n(&Value::from(done)), n(&Value::from(total))
        ));
    }
    let added: String = report["rows"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| format!("<tr><td>{}</td><td class=\"n\">{}</td></tr>", esc(k), n(v)))
        .collect();
    let errors: String = report["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| format!("<pre>{}</pre>", esc(e.as_str().unwrap_or(""))))
        .collect();
    let check = verify.map_or_else(String::new, |v| {
        let (m5, d1) = (&v["m5_total"], &v["daily"]);
        format!(
            "<h2>Check against the old data</h2><table><tr><td>5m built from 1m: OHLC match</td><td class=\"n\">{:.2}% of {}</td></tr><tr><td>Daily closes match</td><td class=\"n\">{:.2}% of {}</td></tr></table><p class=sub>checked {}</p>",
            m5["ohlc_share"].as_f64().unwrap_or(0.0) * 100.0, n(&m5["bars"]), d1["close_share"].as_f64().unwrap_or(0.0) * 100.0, n(&d1["bars"]), esc(v["checked_at"].as_str().unwrap_or(""))
        )
    });
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>Norsty data report</title><style>{STYLE}</style></head><body><main>\n<h1>Data download</h1>\n<div class=\"sub\">Run finished {} · state\n<span class=\"state {}\">{}</span> ·\n{} requests</div>\n<h2>Layers</h2><table><tr><th>Layer</th><th>Progress</th><th class=\"n\">Done</th>\n<th class=\"n\">Errors</th></tr>{rows}</table>\n<h2>Rows written in this run</h2><table>{}</table>\n{}\n{check}\n</main></body></html>\n",
        esc(stamp),
        esc(state),
        esc(state),
        n(&report["requests"]),
        if added.is_empty() { "<tr><td class=sub>none</td></tr>".to_string() } else { added },
        if errors.is_empty() { String::new() } else { format!("<h2>Errors</h2>{errors}") }
    )
}

/// The JSON report, `report-latest.json` and `report-latest.html` (with the newest verify
/// result).
pub fn write(logs: &Path, report: &Value) {
    let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system());
    let body = serde_json::to_string_pretty(report).unwrap_or_default();
    let stamped = logs.join(format!("report-{}.json", now.strftime("%Y%m%d-%H%M%S")));
    let written = std::fs::create_dir_all(logs)
        .and_then(|()| std::fs::write(&stamped, &body))
        .and_then(|()| std::fs::write(logs.join("report-latest.json"), &body));
    if let Err(e) = written {
        tracing::warn!(target: "norsty::ingest", error = %e, "the run report was not written");
    }
    let mut checks: Vec<std::path::PathBuf> = std::fs::read_dir(logs)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("verify-") && n.ends_with(".json"))
        })
        .collect();
    checks.sort();
    let verify: Option<Value> = checks
        .last()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok());
    let path = logs.join("report-latest.html");
    let tmp = path.with_extension("tmp");
    let html = render(report, &now.strftime("%Y-%m-%d %H:%M").to_string(), verify.as_ref());
    if let Err(e) = std::fs::write(&tmp, html).and_then(|()| std::fs::rename(&tmp, &path)) {
        tracing::warn!(target: "norsty::ingest", error = %e, "the HTML report was not written");
    }
}
