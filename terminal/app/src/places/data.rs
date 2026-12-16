//! Settings → Data (a section until 2026-12-01): nothing downloads by itself. Connection shows the Alpaca
//! login, the paper account and the stream; Download takes a ticker, a kind (bars of a
//! timeframe, news, the company's profile and filings from SEC EDGAR) and
//! a span of whole months; Stored shows what each set takes on disk and removes it (whole or
//! some months). Every job is `norsty data …`.

use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use nt_data::proto::data::{DataSet, Downloaded, Listing, Removed};
use nt_kit::theme::{self as t, cap, num};
use nt_kit::{btn, chip, segmented};
use serde_json::Value;

use super::page::Page;
use crate::shell;

const SECTIONS: [&str; 3] = ["CONNECTION", "DOWNLOAD", "STORED"];
const KINDS: [&str; 3] = ["bars", "news", "company"];
const TFS: [&str; 5] = ["1m", "5m", "15m", "1h", "1d"];
const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

fn size(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{b:.0} B")
    }
}

/// The year and month of now in New York.
fn this_month() -> (i64, i64) {
    let (y, m, _) = nt_data::cal::civil(nt_data::cal::ny_day(nt_data::now()));
    (y, i64::from(m))
}

fn month_key(y: i64, m: i64) -> String {
    format!("{y:04}-{m:02}")
}

/// The span picked: (from, to) as `YYYY-MM`; `to` of "now" when it ends today.
fn span(p: &Page) -> (String, String) {
    let (ty, tm) = this_month();
    let fy = p.num("from_y", ty as f64) as i64;
    let fm = p.num("from_m", tm as f64) as i64;
    let to_now = p.num("to_now", 1.0) > 0.5;
    let (uy, um) = (p.num("to_y", ty as f64) as i64, p.num("to_m", tm as f64) as i64);
    (month_key(fy, fm), if to_now { "now".into() } else { month_key(uy, um) })
}

/// A drop-down: the value as a framed chip; a click opens the choices as a menu.
fn dropdown(
    id: &'static str,
    label: String,
    choices: Vec<(String, f64)>,
    key: &'static str,
    cx: &mut Context<Page>,
) -> AnyElement {
    let page = cx.entity().downgrade();
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .py(px(4.))
        .min_w(px(84.))
        .cursor_pointer()
        .border_1()
        .border_color(t::c(0.24))
        .hover(|d| d.border_color(t::acc_hi()).bg(t::c(0.05)))
        .child(div().flex_1().child(num(label, 12.0, t::text())))
        .child(nt_kit::icon(nt_kit::Icon::ChevronDown, 10.0, t::dim()))
        .on_mouse_down(gpui::MouseButton::Left, move |e: &gpui::MouseDownEvent, w, cx| {
            cx.stop_propagation();
            let entries: Vec<nt_kit::overlay::Entry> = choices
                .iter()
                .map(|(l, v)| nt_kit::overlay::Entry::item(v.to_string(), l.clone()))
                .collect();
            let page = page.clone();
            shell::context_menu(cx, w, e.position, entries, 140.0, move |id, _, cx| {
                let Ok(v) = id.parse::<f64>() else { return };
                if page
                    .update(cx, |p, cx| {
                        p.nums.insert(key, v);
                        cx.notify();
                    })
                    .is_err()
                {
                    eprintln!("data: the window is gone");
                }
            });
        })
        .into_any_element()
}

/// A month as two drop-downs: the year and the month.
fn month_picker(
    p: &Page,
    id: &'static str,
    y_key: &'static str,
    m_key: &'static str,
    cx: &mut Context<Page>,
) -> AnyElement {
    let (ty, tm) = this_month();
    let y = p.num(y_key, ty as f64) as i64;
    let m = p.num(m_key, tm as f64) as i64;
    let years: Vec<(String, f64)> =
        (0..11).map(|k| ((ty - k).to_string(), (ty - k) as f64)).collect();
    let months: Vec<(String, f64)> = MONTHS
        .iter()
        .enumerate()
        .map(|(i, n)| (format!("{n} · {:02}", i + 1), (i + 1) as f64))
        .collect();
    let (yid, mid) = if id == "from" { ("from-y", "from-m") } else { ("to-y", "to-m") };
    div()
        .flex()
        .gap(px(6.))
        .child(dropdown(yid, y.to_string(), years, y_key, cx))
        .child(dropdown(mid, MONTHS[(m - 1).clamp(0, 11) as usize].to_string(), months, m_key, cx))
        .into_any_element()
}

fn connection(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    let (a, asked) = match &h.alpaca {
        Some(Ok(status)) => (Some(status.clone()), None),
        Some(Err(error)) => (None, Some(error.clone())),
        None => (None, None),
    };
    let account = a.as_ref().and_then(|a| a.account.clone());
    let w = &h.world;
    let rt = w.realtime.clone();
    let stream = w.stream.clone();
    let acct = w.acct.clone();
    let line = |k: &str, v: String, c: gpui::Hsla| {
        div()
            .flex()
            .gap(px(12.))
            .py(px(3.))
            .child(div().w(px(160.)).child(cap(k.to_string(), 9.5, t::dim())))
            .child(num(v, 12.0, c))
    };
    let ok = a.as_ref().is_some_and(|a| a.ok);
    let keys = a.as_ref().is_some_and(|a| a.keys);
    let error = a.as_ref().and_then(|a| a.error.clone()).or(asked);
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(cap("ALPACA · PAPER ACCOUNT", 11.0, t::acc_hi()))
        .child(line("Login", if keys { "keys set".into() } else { "no keys".into() }, if keys { t::up_c() } else { t::alert() }))
        .child(line(
            "Where the keys are",
            a.as_ref().map_or(String::new(), |a| a.sources.iter().map(|x| format!("{} · {}", x.name, x.from)).collect::<Vec<_>>().join("   ")),
            t::text_a(0.7),
        ))
        .child(line("Paper account", if ok { format!("{} · {}", account.as_ref().and_then(|x| x.account.clone()).unwrap_or_default(), account.as_ref().and_then(|x| x.status.clone()).unwrap_or_default()) } else { error.unwrap_or_else(|| "not checked".to_owned()) }, if ok { t::text() } else { t::down_c() }))
        .children(acct.map(|ac| line("Equity", format!("{} · buying power {}", t::money(ac.equity, false), t::money(ac.buying_power, false)), t::text())))
        .child(line("Market data feed", account.as_ref().map_or("iex", |x| x.feed.as_str()).to_uppercase(), t::text()))
        .child(line("Stream", if stream.0.is_empty() { "starting".into() } else { format!("{} {}", stream.0, stream.1) }, if stream.0 == "live" { t::up_c() } else { t::alert() }))
        .child(line("On the stream", format!("{} of 30 · {}", rt.len(), rt.join(" ")), t::text_a(0.8)))
        .child(line("Store", account.as_ref().map_or(String::new(), |x| x.data.clone()), t::text_a(0.7)))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .pt(px(10.))
                .child(btn("data-login", "Alpaca login…").small().on_click(cx.listener(|_, _, w, cx| shell::run_with(cx, "settings", w))))
                .child(btn("data-reconnect", "Reconnect").small().on_click(cx.listener(|p, _, _, cx| p.hub.update(cx, |h, _| h.relogin())))),
        )
        .child(div().pt(px(12.)).child(t::body(
            "The free plan streams 30 symbols: the top of the open watchlist. Historical bars older than 15 minutes come from SIP; the stream and the snapshots from IEX. The company's profile and filings come from SEC EDGAR with your NORSTY_SEC_USER_AGENT.",
            11.0,
            t::faint(),
        )))
        .into_any_element()
}

fn download(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let sym_in = p.input("dl-sym", "Ticker", "", cx);
    let kind_i = p.num("kind", 0.0) as usize;
    let tf_i = p.num("tf", 0.0) as usize;
    let to_now = p.num("to_now", 1.0) > 0.5;
    let sym = p.text("dl-sym").trim().to_uppercase();
    let kind = KINDS[kind_i.min(KINDS.len() - 1)];
    let ranged = matches!(kind, "bars" | "news");
    let (from, to) = span(p);
    let jobs: Vec<(String, String)> = p
        .strs
        .get("dl-jobs")
        .map(|s| {
            s.lines()
                .filter_map(|l| l.split_once('\t'))
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let from_picker = month_picker(p, "from", "from_y", "from_m", cx);
    let to_picker = month_picker(p, "to", "to_y", "to_m", cx);
    let (ty, tm) = this_month();
    let preset = |id: &'static str, label: &'static str, f: (i64, i64), cx: &mut Context<Page>| {
        chip(id, label, false, None).on_click(cx.listener(move |p, _, _, cx| {
            p.nums.insert("from_y", f.0 as f64);
            p.nums.insert("from_m", f.1 as f64);
            p.nums.insert("to_now", 1.0);
            cx.notify();
        }))
    };
    let back = |n: i64| {
        let k = ty * 12 + (tm - 1) - n;
        (k / 12, k % 12 + 1)
    };
    let busy = p.busy("dl");
    if let Some(r) = p.data.remove("dl") {
        let read =
            r.and_then(|v| serde_json::from_value::<Downloaded>(v).map_err(|e| e.to_string()));
        let line = match read {
            Ok(v) => format!(
                "done\t{} {} {} · {} rows",
                v.kind,
                v.symbol,
                v.timeframe.unwrap_or_default(),
                v.rows
            ),
            Err(e) => format!("failed\t{e}"),
        };
        let mut all = p.strs.get("dl-jobs").cloned().unwrap_or_default();
        all = format!("{line}\n{all}");
        p.strs.insert("dl-jobs", all.lines().take(12).collect::<Vec<_>>().join("\n"));
        p.data.remove("stored");
    }
    let go = {
        let (sym, from, to) = (sym.clone(), from.clone(), to.clone());
        move |p: &mut Page, cx: &mut Context<Page>| {
            if sym.is_empty() {
                return;
            }
            let mut args = vec!["get".to_string(), kind.to_string(), sym.clone()];
            if kind == "bars" {
                args.extend(["--tf".into(), TFS[tf_i.min(4)].into()]);
            }
            if ranged {
                args.extend(["--from".into(), from.clone(), "--to".into(), to.clone()]);
            }
            let line = format!("running\t{}", args[1..].join(" "));
            let all = p.strs.get("dl-jobs").cloned().unwrap_or_default();
            p.strs.insert("dl-jobs", format!("{line}\n{all}"));
            p.fetch("dl", args, cx);
        }
    };
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(cap("DOWNLOAD FOR ONE TICKER", 11.0, t::acc_hi()))
        .child(
            div().flex().gap(px(10.)).items_center().child(div().w(px(160.)).child(sym_in)).child(
                segmented(
                    "dl-kind",
                    &["Bars", "News", "Company"],
                    kind_i,
                    cx.listener(|p, i: &usize, _, cx| {
                        p.nums.insert("kind", *i as f64);
                        cx.notify();
                    }),
                ),
            ),
        )
        .when(kind == "bars", |d| {
            d.child(
                div()
                    .flex()
                    .gap(px(10.))
                    .items_center()
                    .child(cap("TIMEFRAME", 9.5, t::dim()))
                    .child(segmented(
                        "dl-tf",
                        &TFS,
                        tf_i,
                        cx.listener(|p, i: &usize, _, cx| {
                            p.nums.insert("tf", *i as f64);
                            cx.notify();
                        }),
                    ))
                    .child(t::body(
                        "1m and 1d feed the backtests; 5m, 15m and 1h are kept for the charts",
                        10.0,
                        t::faint(),
                    )),
            )
        })
        .when(ranged, |d| {
            d.child(
                div()
                    .flex()
                    .gap(px(6.))
                    .items_center()
                    .child(cap("QUICK", 9.5, t::dim()))
                    .child(preset("p-month", "this month", back(0), cx))
                    .child(preset("p-3m", "last 3 months", back(2), cx))
                    .child(preset("p-6m", "last 6 months", back(5), cx))
                    .child(preset("p-year", "this year", (ty, 1), cx))
                    .child(preset("p-12m", "last 12 months", back(11), cx))
                    .child(chip("p-lastyear", "last year", false, None).on_click(cx.listener(
                        move |p, _, _, cx| {
                            p.nums.insert("from_y", (ty - 1) as f64);
                            p.nums.insert("from_m", 1.0);
                            p.nums.insert("to_y", (ty - 1) as f64);
                            p.nums.insert("to_m", 12.0);
                            p.nums.insert("to_now", 0.0);
                            cx.notify();
                        },
                    ))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(24.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(cap("FROM THE MONTH", 9.5, t::dim()))
                            .child(from_picker),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .items_center()
                                    .child(cap("TO", 9.5, t::dim()))
                                    .child(chip("to-now", "today", to_now, None).on_click(
                                        cx.listener(move |p, _, _, cx| {
                                            p.nums.insert("to_now", if to_now { 0.0 } else { 1.0 });
                                            cx.notify();
                                        }),
                                    )),
                            )
                            .when(!to_now, |d| d.child(to_picker)),
                    ),
            )
        })
        .when(!ranged, |d| {
            d.child(t::body(
                "The company's profile and filing list from SEC EDGAR.",
                11.0,
                t::faint(),
            ))
        })
        .child(
            div()
                .flex()
                .gap(px(10.))
                .items_center()
                .child(
                    btn("dl-go", if busy { "Downloading…" } else { "Download" })
                        .primary()
                        .disabled(sym.is_empty() || busy)
                        .on_click(cx.listener(move |p, _, _, cx| go(p, cx))),
                )
                .child(num(
                    if ranged {
                        format!(
                            "{sym} · {kind}{} · {from} → {to}",
                            if kind == "bars" {
                                format!(" {}", TFS[tf_i.min(4)])
                            } else {
                                String::new()
                            }
                        )
                    } else {
                        format!("{sym} · {kind}")
                    },
                    11.0,
                    t::dim(),
                )),
        )
        .child(div().flex().flex_col().gap(px(2.)).pt(px(8.)).children(jobs.into_iter().map(
            |(state, text)| {
                let c = match state.as_str() {
                    "done" => t::up_c(),
                    "failed" => t::down_c(),
                    _ => t::acc(),
                };
                div()
                    .flex()
                    .gap(px(10.))
                    .child(div().w(px(60.)).child(cap(state.to_uppercase(), 9.0, c)))
                    .child(t::body(text, 11.0, t::text_a(0.8)))
            },
        )))
        .into_any_element()
}

/// The months of `months` (`YYYY-MM`) as contiguous runs: (first, last).
fn runs(months: &[String]) -> Vec<(String, String)> {
    let key = |m: &str| -> Option<i64> {
        let (y, mo) = m.split_once('-')?;
        Some(y.parse::<i64>().ok()? * 12 + mo.parse::<i64>().ok()? - 1)
    };
    let mut ks: Vec<i64> = months.iter().filter_map(|m| key(m)).collect();
    ks.sort();
    ks.dedup();
    let name = |k: i64| month_key(k / 12, k % 12 + 1);
    let mut out: Vec<(i64, i64)> = Vec::new();
    for k in ks {
        match out.last_mut() {
            Some(r) if r.1 + 1 == k => r.1 = k,
            _ => out.push((k, k)),
        }
    }
    out.into_iter().map(|(a, b)| (name(a), name(b))).collect()
}

/// `norsty data rm` once per run of months, one after another, as one job.
fn remove_runs(
    base: Vec<String>,
    spans: Vec<(String, String)>,
) -> std::sync::mpsc::Receiver<Result<Value, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut removed = 0u64;
        let mut last: Result<Option<Removed>, String> = Ok(None);
        for (a, b) in spans {
            let mut args = base.clone();
            args.extend(["--from".into(), a, "--to".into(), b]);
            let answer = match crate::feed::data(args).recv() {
                Ok(answer) => answer
                    .and_then(|v| serde_json::from_value::<Removed>(v).map_err(|e| e.to_string())),
                Err(e) => Err(e.to_string()),
            };
            match answer {
                Ok(run) => {
                    removed += run.removed;
                    last = Ok(Some(run));
                }
                Err(e) => {
                    last = Err(e);
                    break;
                }
            }
        }
        // The last run's answer, with the files of every run.
        let answer = last.and_then(|run| {
            serde_json::to_value(run.map(|run| Removed { removed, ..run }))
                .map_err(|e| e.to_string())
        });
        if tx.send(answer).is_err() {
            eprintln!("data: the window is gone");
        }
    });
    rx
}

/// A share of the whole as a thin bar.
fn share_bar(part: u64, total: u64, c: gpui::Hsla) -> gpui::Div {
    let f = if total == 0 { 0.0 } else { (part as f32 / total as f32).clamp(0.0, 1.0) };
    div()
        .h(px(3.))
        .w_full()
        .bg(t::c(0.08))
        .child(div().h_full().w(gpui::relative(f.max(0.004))).bg(c))
}

fn kind_color(kind: &str) -> gpui::Hsla {
    match kind {
        "bars" => t::acc_hi(),
        "news" => t::info(),
        _ => t::up_c(),
    }
}

/// Stored (redrawn 2026-12-01): cards of what the store holds by kind with their share of
/// the disk; every ticker by size; a ticker opens its sets, each with its months as a grid of
/// years. Months are picked by a click (a whole year by its label) and removed together;
/// a set goes whole with its own button.
fn stored(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let filter_in = p.input("st-sym", "Find a ticker…", "", cx);
    let typed = p.text("st-sym").trim().to_uppercase();
    let open = p.strs.get("st-open").cloned().unwrap_or_default();
    if p.got("stored").is_none() && !p.busy("stored") && p.failed("stored").is_none() {
        p.fetch("stored", vec!["list".to_string()], cx);
    }
    if !open.is_empty() && p.strs.get("st-for").map(String::as_str) != Some(open.as_str()) {
        p.strs.insert("st-for", open.clone());
        p.data.remove("stored-sym");
    }
    if !open.is_empty()
        && p.got("stored-sym").is_none()
        && !p.busy("stored-sym")
        && p.failed("stored-sym").is_none()
    {
        p.fetch("stored-sym", vec!["list".to_string(), open.clone()], cx);
    }
    if let Some(r) = p.data.remove("rm") {
        match r.and_then(|v| serde_json::from_value::<Removed>(v).map_err(|e| e.to_string())) {
            Ok(v) => shell::toast(
                cx,
                "Removed",
                &format!("{} {} {} · {} files", v.kind, v.symbol, v.timeframe, v.removed),
                nt_kit::overlay::ToastKind::Ok,
            ),
            Err(e) => shell::toast(cx, "Not removed", &e, nt_kit::overlay::ToastKind::Important),
        }
        p.data.remove("stored");
        p.data.remove("stored-sym");
        p.strs.remove("st-picked");
    }
    let listing = p.read::<Listing>("stored");
    let sets: Vec<DataSet> = listing.as_ref().map(|l| l.sets.clone()).unwrap_or_default();
    let total = listing.as_ref().map_or(0, |l| l.bytes);
    let root = listing.as_ref().map(|l| l.root.clone()).unwrap_or_default();
    // The cards: each kind (bars by timeframe) with its size, sets and tickers.
    let kinds: Vec<(String, &str, u64, usize, usize)> = [
        ("bars", "1m"),
        ("bars", "5m"),
        ("bars", "15m"),
        ("bars", "1h"),
        ("bars", "1d"),
        ("news", ""),
        ("company", ""),
    ]
    .iter()
    .map(|(k, tf)| {
        let m: Vec<&DataSet> =
            sets.iter().filter(|x| x.kind == *k && (tf.is_empty() || x.timeframe == *tf)).collect();
        let mut syms: Vec<&str> = m.iter().map(|x| x.symbol.as_str()).collect();
        syms.sort();
        syms.dedup();
        (
            format!("{k} {tf}").trim().to_string(),
            *k,
            m.iter().map(|x| x.bytes).sum(),
            m.len(),
            syms.len(),
        )
    })
    .filter(|x| x.2 > 0)
    .collect();
    // Tickers by size.
    let mut by_sym: std::collections::BTreeMap<String, (u64, Vec<String>)> =
        std::collections::BTreeMap::new();
    for x in &sets {
        if x.symbol == "*" {
            continue;
        }
        let e = by_sym.entry(x.symbol.clone()).or_default();
        e.0 += x.bytes;
        let k = format!("{} {}", x.kind, x.timeframe).trim().to_string();
        if !e.1.contains(&k) {
            e.1.push(k);
        }
    }
    let mut syms: Vec<(String, u64, Vec<String>)> = by_sym
        .into_iter()
        .map(|(s, (b, k))| (s, b, k))
        .filter(|(s, _, _)| typed.is_empty() || s.starts_with(&typed))
        .collect();
    syms.sort_by(|a, b| b.1.cmp(&a.1));
    let nsyms = syms.len();
    let biggest = syms.first().map_or(1, |x| x.1.max(1));
    let cards = div().flex().flex_wrap().gap(px(10.)).children(kinds.into_iter().map(
        |(label, k, b, n, ns)| {
            let c = kind_color(k);
            div()
                .w(px(168.))
                .p(px(10.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .border_1()
                .border_color(t::alpha(c, 0.3))
                .bg(t::alpha(c, 0.05))
                .child(cap(label.to_uppercase(), 9.5, c))
                .child(num(size(b), 17.0, t::text()))
                .child(share_bar(b, total, c))
                .child(num(
                    format!(
                        "{ns} tickers · {n} sets · {:.0}%",
                        if total > 0 { b as f64 * 100.0 / total as f64 } else { 0.0 }
                    ),
                    10.0,
                    t::faint(),
                ))
        },
    ));
    let list = div().flex().flex_col().children(syms.into_iter().take(200).enumerate().map(
        |(i, (s, b, kinds))| {
            let on = s == open;
            let s2 = s.clone();
            div()
                .id(SharedString::from(format!("st-row-{i}")))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(8.))
                .py(px(4.))
                .cursor_pointer()
                .border_l_2()
                .border_color(if on { t::acc_hi() } else { t::alpha(t::acc(), 0.0) })
                .when(on, |d| d.bg(t::alpha(t::acc(), 0.12)))
                .hover(|d| d.bg(t::c(0.05)))
                .child(div().w(px(70.)).child(num(
                    s,
                    12.0,
                    if on { t::acc_hi() } else { t::text() },
                )))
                .child(div().w(px(120.)).child(share_bar(b, biggest, t::alpha(t::acc_hi(), 0.7))))
                .child(div().w(px(80.)).flex().justify_end().child(num(
                    size(b),
                    11.0,
                    t::text_a(0.85),
                )))
                .child(div().flex_1().min_w(px(0.)).child(num(kinds.join(" · "), 10.0, t::dim())))
                .on_click(cx.listener(move |p, _, _, cx| {
                    let now = p.strs.get("st-open").cloned().unwrap_or_default();
                    p.strs.insert("st-open", if now == s2 { String::new() } else { s2.clone() });
                    p.strs.remove("st-picked");
                    cx.notify();
                }))
        },
    ));
    let detail = (!open.is_empty()).then(|| stored_sets(p, &open, cx));
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(cap("THE LOCAL STORE", 11.0, t::acc_hi()))
                        .child(num(size(total), 26.0, t::text())),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .pb(px(4.))
                        .child(num(
                            format!("{nsyms} tickers · {} sets", sets.len()),
                            12.0,
                            t::dim(),
                        ))
                        .child(num(root, 10.0, t::faint())),
                )
                .child(div().flex_1())
                .when(p.busy("stored"), |d| {
                    d.child(nt_kit::pnf_loader(
                        "st-load",
                        None,
                        22.0,
                        Some("reading the store…".into()),
                    ))
                })
                .child(btn("st-refresh", "Refresh").small().on_click(cx.listener(
                    |p, _, _, cx| {
                        p.data.remove("stored");
                        p.data.remove("stored-sym");
                        cx.notify();
                    },
                ))),
        )
        .child(cards)
        .child(
            div()
                .flex()
                .gap(px(10.))
                .items_center()
                .pt(px(4.))
                .child(cap("TICKERS BY SIZE", 10.0, t::dim()))
                .child(div().w(px(220.)).child(filter_in))
                .child(t::body("click a ticker: its sets and months", 10.5, t::faint())),
        )
        .child(
            div()
                .flex()
                .gap(px(14.))
                .child(
                    div()
                        .id("st-list")
                        .w(px(520.))
                        .flex_shrink_0()
                        .max_h(px(560.))
                        .overflow_y_scroll()
                        .child(list),
                )
                .children(detail),
        )
        .into_any_element()
}

/// One ticker's sets: each with its months as a grid (a row a year, a cell a month).
fn stored_sets(p: &mut Page, sym: &str, cx: &mut Context<Page>) -> AnyElement {
    let sets: Vec<DataSet> =
        p.read::<Listing>("stored-sym").map(|l| l.sets.clone()).unwrap_or_default();
    let picked: Vec<String> = p
        .strs
        .get("st-picked")
        .map(|s| s.split(',').filter(|x| !x.is_empty()).map(str::to_string).collect())
        .unwrap_or_default();
    let busy = p.busy("rm");
    let mut col = div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(14.)).child(
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(num(sym.to_string(), 18.0, t::acc_hi()))
            .child(num(
                if p.busy("stored-sym") {
                    "reading…".to_string()
                } else {
                    format!("{} sets", sets.len())
                },
                11.0,
                t::dim(),
            )),
    );
    for (si, x) in sets.iter().enumerate() {
        let kind = x.kind.clone();
        let tf = x.timeframe.clone();
        let set_key = format!("{kind}/{tf}");
        let months: Vec<String> = x.months.clone().unwrap_or_default();
        let dated = months.iter().all(|m| m.len() == 7 && m.as_bytes()[4] == b'-');
        let mut base = vec!["rm".to_string(), kind.clone(), sym.to_string()];
        if kind == "bars" {
            base.extend(["--tf".into(), tf.clone()]);
        }
        let all_args = base.clone();
        let label = format!("{sym} {kind} {tf}").trim().to_string();
        let mine: Vec<String> = picked
            .iter()
            .filter_map(|k| k.strip_prefix(&format!("{set_key}:")).map(str::to_string))
            .collect();
        let c = kind_color(&kind);
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(10.))
            .border_1()
            .border_color(t::alpha(c, 0.25))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(cap(format!("{kind} {tf}").trim().to_uppercase(), 10.5, c))
                    .child(num(size(x.bytes), 11.5, t::text()))
                    .child(num(if dated { format!("{} months", months.len()) } else { months.join(", ") }, 10.5, t::faint()))
                    .child(div().flex_1())
                    .when(!mine.is_empty(), |d| {
                        let spans = runs(&mine);
                        let base = base.clone();
                        let n = mine.len();
                        d.child(btn(SharedString::from(format!("st-rm-m-{si}")), format!("Delete {n} month{}", if n == 1 { "" } else { "s" })).small().danger().disabled(busy).on_click(cx.listener(move |p, _, _, cx| {
                            let rx = remove_runs(base.clone(), spans.clone());
                            p.fetch_rx("rm", rx, cx);
                        })))
                    })
                    .child(btn(SharedString::from(format!("st-rm-all-{si}")), "Delete the set").small().disabled(busy).on_click(cx.listener(move |_, _, w, cx| {
                        let args = all_args.clone();
                        let page = cx.entity().downgrade();
                        shell::confirm(cx, w, &format!("Delete {label}?"), "Every month of it goes from the local store; download it again any time.", "Delete", true, move |_, cx| {
                            if let Err(e) = page.update(cx, |p, cx| p.fetch("rm", args, cx)) {
                                eprintln!("data: the page is gone: {e}");
                            }
                        });
                    }))),
            );
        if dated && !months.is_empty() {
            let mut years: Vec<i64> = months.iter().filter_map(|m| m[..4].parse().ok()).collect();
            years.sort();
            years.dedup();
            let head =
                div().flex().gap(px(3.)).child(div().w(px(44.))).children(MONTHS.iter().map(|m| {
                    div().w(px(30.)).child(num(
                        m.chars().take(1).collect::<String>(),
                        9.0,
                        t::faint(),
                    ))
                }));
            card = card.child(head);
            for y in years {
                let in_year: Vec<String> =
                    (1..=12).map(|mo| month_key(y, mo)).filter(|k| months.contains(k)).collect();
                let sk = set_key.clone();
                let year_ids: Vec<String> = in_year.iter().map(|m| format!("{sk}:{m}")).collect();
                let mut row = div().flex().gap(px(3.)).child(
                    div()
                        .id(SharedString::from(format!("st-y-{si}-{y}")))
                        .w(px(44.))
                        .cursor_pointer()
                        .hover(|d| d.bg(t::c(0.08)))
                        .child(num(y.to_string(), 10.5, t::text_a(0.7)))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            let mut now: Vec<String> = p
                                .strs
                                .get("st-picked")
                                .map(|s| {
                                    s.split(',')
                                        .filter(|x| !x.is_empty())
                                        .map(str::to_string)
                                        .collect()
                                })
                                .unwrap_or_default();
                            let all = year_ids.iter().all(|k| now.contains(k));
                            now.retain(|k| !year_ids.contains(k));
                            if !all {
                                now.extend(year_ids.iter().cloned());
                            }
                            p.strs.insert("st-picked", now.join(","));
                            cx.notify();
                        })),
                );
                for mo in 1..=12 {
                    let mk = month_key(y, mo);
                    let has = months.contains(&mk);
                    let id = format!("{set_key}:{mk}");
                    let on = picked.contains(&id);
                    row = row.child(
                        div()
                            .id(SharedString::from(format!("st-m-{si}-{y}-{mo}")))
                            .w(px(30.))
                            .h(px(16.))
                            .border_1()
                            .border_color(if on {
                                t::alert()
                            } else if has {
                                t::alpha(c, 0.5)
                            } else {
                                t::c(0.06)
                            })
                            .bg(if on {
                                t::alpha(t::alert(), 0.45)
                            } else if has {
                                t::alpha(c, 0.28)
                            } else {
                                t::alpha(t::acc(), 0.0)
                            })
                            .when(has, |d| {
                                d.cursor_pointer().hover(|d| d.border_color(t::text())).on_click(
                                    cx.listener(move |p, _, _, cx| {
                                        let mut now: Vec<String> = p
                                            .strs
                                            .get("st-picked")
                                            .map(|s| {
                                                s.split(',')
                                                    .filter(|x| !x.is_empty())
                                                    .map(str::to_string)
                                                    .collect()
                                            })
                                            .unwrap_or_default();
                                        if let Some(i) = now.iter().position(|k| *k == id) {
                                            now.remove(i);
                                        } else {
                                            now.push(id.clone());
                                        }
                                        p.strs.insert("st-picked", now.join(","));
                                        cx.notify();
                                    }),
                                )
                            }),
                    );
                }
                card = card.child(row);
            }
        }
        col = col.child(card);
    }
    if !sets.is_empty() {
        col = col.child(t::body("A filled cell is a month in the store: click to pick it, a year's label picks the year; picked months go with Delete.", 10.5, t::faint()));
    }
    col.into_any_element()
}

pub fn data(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let sec = p.sub.min(2);
    let nav = div()
        .w(px(200.))
        .flex_shrink_0()
        .border_r_1()
        .border_color(t::c(0.1))
        .pt(px(14.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().px(px(14.)).pb(px(8.)).child(cap("DATA", 13.0, t::acc_hi())))
        .children(SECTIONS.iter().enumerate().map(|(i, name)| {
            let on = i == sec;
            div()
                .id(("data-nav", i))
                .px(px(14.))
                .py(px(6.))
                .cursor_pointer()
                .border_l_2()
                .border_color(if on { t::acc_hi() } else { t::alpha(t::acc(), 0.0) })
                .when(on, |d| d.bg(t::alpha(t::acc(), 0.08)))
                .hover(|d| d.bg(t::c(0.05)))
                .child(cap(*name, 10.5, if on { t::text() } else { t::dim() }))
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.sub = i;
                    cx.notify();
                }))
        }));
    let body = match sec {
        0 => connection(p, cx),
        1 => download(p, cx),
        _ => stored(p, cx),
    };
    div()
        .size_full()
        .flex()
        .child(nav)
        .child(
            div().id("data-body").flex_1().min_w(px(0.)).overflow_y_scroll().p(px(18.)).child(body),
        )
        .into_any_element()
}
