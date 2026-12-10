//! The company window (2026-11-30): what the company is (its name, industry, exchange
//! and address) and its filings from SEC EDGAR, and the company's own news. No
//! fundamentals: P&F is the only analytics (2026-12-09). Opening the window fetches the
//! profile from the local copy, or from SEC when it is older than twelve hours. Each tab's refresh sits at the right end of the tabs; while
//! it fetches, the loader is in the middle of the window (2026-12-01).

use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use nt_kit::Icon;
use nt_kit::theme::{self as t, cap, num};
use serde_json::Value;

use super::Arg;
use super::page::{Page, scroll};

fn sym_of(p: &Page) -> String {
    match &p.arg {
        Some(Arg::Symbol(s)) => s.clone(),
        _ => String::new(),
    }
}

fn open_url(url: &str) {
    if let Err(e) = std::process::Command::new("/usr/bin/open").arg(url).spawn() {
        eprintln!("company: {e}");
    }
}

/// The loader in the middle of the window while `name` is asked, the error when it failed.
fn wait(p: &Page, name: &str, what: &str) -> Option<AnyElement> {
    if let Some(e) = p.failed(name) {
        return Some(
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(nt_kit::empty(format!("No {what}"), e.to_string()))
                .into_any_element(),
        );
    }
    p.got(name).is_none().then(|| {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(nt_kit::pnf_loader(
                SharedString::from(format!("load-{name}")),
                None,
                64.0,
                Some(format!("Fetching the {what}…")),
            ))
            .into_any_element()
    })
}

fn section(title: &str) -> gpui::Div {
    div().pt(px(10.)).pb(px(2.)).border_b_1().border_color(t::c(0.08)).child(cap(
        title.to_uppercase(),
        10.0,
        t::acc_hi(),
    ))
}

fn form_color(form: &str) -> gpui::Hsla {
    match form {
        "10-K" | "10-K/A" => t::acc_hi(),
        "10-Q" | "10-Q/A" => t::info(),
        "8-K" => t::agent(),
        _ => t::dim(),
    }
}

fn overview(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    if let Some(w) = wait(p, "company", "company profile") {
        return w;
    }
    let v = p.got("company").cloned().unwrap_or(Value::Null);
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let list = |k: &str| {
        v[k].as_array().map_or(String::new(), |a| {
            a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", ")
        })
    };
    let fy = s("fiscal_year_end");
    let filings: Vec<Value> = v["filings"].as_array().cloned().unwrap_or_default();
    let sym = sym_of(p);
    let h = p.h(cx);
    let q = h.world.quote(&sym).cloned().unwrap_or_default();
    let closes: Vec<f64> = h.world.daily(&sym).iter().rev().take(250).rev().map(|b| b.c).collect();
    let year_chg = match (closes.first(), closes.last()) {
        (Some(a), Some(b)) if *a > 0.0 => Some(b / a - 1.0),
        _ => None,
    };
    let chg = if q.prev > 0.0 { q.px / q.prev - 1.0 } else { 0.0 };
    let line = |k: &str, val: String| {
        div()
            .flex()
            .gap(px(12.))
            .py(px(3.))
            .border_b_1()
            .border_color(t::c(0.05))
            .child(div().w(px(130.)).child(cap(k.to_uppercase(), 9.0, t::dim())))
            .child(div().flex_1().min_w(px(0.)).child(t::body(val, 11.5, t::text_a(0.88))))
    };
    let industry = s("industry");
    scroll(
        "co-overview",
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(14.))
                    .child(t::big(sym, 30.0, t::acc_hi()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .pb(px(3.))
                            .child(t::body(s("name"), 16.0, t::text()))
                            .child(num(
                                format!(
                                    "{} · {}",
                                    list("exchanges"),
                                    if industry.is_empty() { "—" } else { industry.as_str() }
                                ),
                                10.5,
                                t::dim(),
                            )),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .child(num(
                                if q.px > 0.0 { format!("{:.2}", q.px) } else { "—".into() },
                                22.0,
                                t::text(),
                            ))
                            .child(num(
                                format!("{:+.2}% today", chg * 100.0),
                                11.0,
                                t::updown(chg),
                            )),
                    ),
            )
            .when(closes.len() > 2, |d| {
                d.child(div().h(px(64.)).child(nt_kit::spark(
                    closes.clone(),
                    t::updown(year_chg.unwrap_or(0.0)),
                    1000.0,
                    64.0,
                )))
                .child(num(
                    format!(
                        "a year of closes · {}",
                        year_chg.map_or("—".into(), |c| format!("{:+.1}%", c * 100.0))
                    ),
                    9.5,
                    t::faint(),
                ))
            })
            .child(section("The company"))
            .child(
                div()
                    .flex()
                    .gap(px(24.))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(line("Industry", format!("{industry} (SIC {})", s("sic"))))
                            .child(line("Tickers", list("tickers")))
                            .child(line("Incorporated", s("state")))
                            .child(line("CIK", v["cik"].to_string()))
                            .child(line(
                                "Fiscal year ends",
                                if fy.len() == 4 {
                                    format!("{}/{}", &fy[..2], &fy[2..])
                                } else {
                                    fy
                                },
                            ))
                            .child(line("Latest report", s("last_report"))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(line("Address", s("address")))
                            .child(line("Phone", s("phone")))
                            .child(line(
                                "Website",
                                if s("website").is_empty() { "—".into() } else { s("website") },
                            )),
                    ),
            )
            .child(section(&format!("Filings · {}", filings.len())))
            .child(div().flex().flex_col().children(filings.into_iter().enumerate().map(
                |(i, f)| {
                    let url = f["url"].as_str().unwrap_or("").to_string();
                    let form = f["form"].as_str().unwrap_or("").to_string();
                    let c = form_color(&form);
                    div()
                        .id(("filing", i))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .py(px(3.))
                        .px(px(4.))
                        .cursor_pointer()
                        .hover(|d| d.bg(t::c(0.05)))
                        .child(div().w(px(90.)).child(num(
                            f["filed"].as_str().unwrap_or("").to_string(),
                            11.0,
                            t::dim(),
                        )))
                        .child(
                            div().w(px(64.)).child(
                                div()
                                    .px(px(5.))
                                    .border_1()
                                    .border_color(t::alpha(c, 0.5))
                                    .bg(t::alpha(c, 0.1))
                                    .child(num(form, 10.5, c)),
                            ),
                        )
                        .child(div().flex_1().min_w(px(0.)).child(t::body(
                            f["description"].as_str().unwrap_or("").to_string(),
                            11.0,
                            t::text_a(0.8),
                        )))
                        .child(nt_kit::icon(Icon::Link, 10.0, t::faint()))
                        .on_click(move |_, _, _| open_url(&url))
                },
            ))),
    )
}

fn news(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let sym = sym_of(p);
    if p.got("news").is_none() && !p.busy("news") && p.failed("news").is_none() {
        p.fetch("news", vec!["news".into(), sym, "--limit".into(), "150".into()], cx);
    }
    if let Some(w) = wait(p, "news", "news") {
        return w;
    }
    let sym = sym_of(p);
    let items: Vec<Value> =
        p.got("news").and_then(|v| v["items"].as_array().cloned()).unwrap_or_default();
    let mine: Vec<Value> = items
        .into_iter()
        .filter(|n| {
            n["symbols"]
                .as_array()
                .is_some_and(|a| a.iter().any(|s| s.as_str() == Some(&sym)) && a.len() <= 4)
        })
        .collect();
    if mine.is_empty() {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(nt_kit::empty(
                "No news of its own",
                "the last two weeks; older months: Settings → Data → Download → News",
            ))
            .into_any_element();
    }
    let today = nt_data::cal::ny_day(nt_data::now());
    let group = |tm: i64| match today - nt_data::cal::ny_day(tm) {
        0 => "TODAY".to_string(),
        1 => "YESTERDAY".to_string(),
        2..=6 => "THIS WEEK".to_string(),
        _ => t::date(tm).to_uppercase(),
    };
    let mut rows: Vec<AnyElement> = Vec::new();
    let mut last = String::new();
    for (i, n) in mine.into_iter().enumerate() {
        let at = n["t"].as_i64().unwrap_or(0);
        let g = group(at);
        if g != last {
            rows.push(
                div()
                    .pt(px(if rows.is_empty() { 0. } else { 10. }))
                    .pb(px(4.))
                    .border_b_1()
                    .border_color(t::c(0.08))
                    .child(cap(g.clone(), 10.0, t::acc_hi()))
                    .into_any_element(),
            );
            last = g;
        }
        let url = n["url"].as_str().unwrap_or("").to_string();
        let others: Vec<String> = n["symbols"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(str::to_string))
            .filter(|s| *s != sym)
            .collect();
        rows.push(
            div()
                .id(("co-news", i))
                .flex()
                .gap(px(12.))
                .py(px(6.))
                .px(px(4.))
                .cursor_pointer()
                .border_b_1()
                .border_color(t::c(0.04))
                .hover(|d| d.bg(t::c(0.04)))
                .child(div().w(px(54.)).flex_shrink_0().child(num(t::hm(at), 11.0, t::dim())))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().px(px(5.)).border_1().border_color(t::c(0.16)).child(
                                    cap(
                                        n["source"].as_str().unwrap_or("").to_uppercase(),
                                        8.5,
                                        t::text_a(0.6),
                                    ),
                                ))
                                .children((!others.is_empty()).then(|| {
                                    num(format!("also {}", others.join(" ")), 9.5, t::faint())
                                })),
                        )
                        .child(t::body(
                            n["headline"].as_str().unwrap_or("").to_string(),
                            13.0,
                            t::text(),
                        ))
                        .when(!n["summary"].as_str().unwrap_or("").is_empty(), |d| {
                            d.child(t::body(
                                n["summary"].as_str().unwrap_or("").to_string(),
                                11.0,
                                t::text_a(0.65),
                            ))
                        }),
                )
                .child(nt_kit::icon(Icon::Link, 10.0, t::faint()))
                .on_click(move |_, _, _| {
                    if !url.is_empty() {
                        open_url(&url);
                    }
                })
                .into_any_element(),
        );
    }
    scroll("co-news", div().flex().flex_col().children(rows))
}

pub fn company(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let sym = sym_of(p);
    // The profile comes with the window.
    if !p.flag("asked") {
        p.flags.insert("asked", true);
        p.fetch("company", vec!["company".into(), sym.clone()], cx);
    }
    let names: Vec<SharedString> =
        ["OVERVIEW", "NEWS"].iter().map(|s| SharedString::from(*s)).collect();
    // The tab's refresh at the right end of the tabs, lightly lit.
    let (job, label, args): (&'static str, &'static str, Vec<String>) = match p.tab {
        0 => ("company", "Ask SEC again", vec!["company".into(), sym, "--refresh".into()]),
        _ => (
            "news",
            "Refresh",
            vec!["news".into(), sym, "--limit".into(), "150".into(), "--refresh".into()],
        ),
    };
    let busy = p.busy(job);
    // The demo's SEC data ships with it: nothing to ask again.
    let demo = p.h(cx).world.demo;
    let refresh = div()
        .id("co-refresh")
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(3.))
        .mb(px(4.))
        .cursor_pointer()
        .border_1()
        .border_color(t::alpha(t::acc_hi(), 0.45))
        .bg(t::alpha(t::acc_hi(), 0.1))
        .hover(|d| d.bg(t::alpha(t::acc_hi(), 0.2)))
        .when(busy, |d| d.opacity(0.5))
        .child(nt_kit::icon(Icon::Restore, 11.0, t::acc_hi()))
        .child(cap(if busy { "Fetching…" } else { label }, 9.5, t::acc_hi()))
        .on_click(cx.listener(move |p, _, _, cx| {
            if p.busy(job) {
                return;
            }
            p.data.remove(job);
            p.fetch(job, args.clone(), cx);
        }));
    let tabs = div()
        .flex()
        .items_end()
        .px(px(12.))
        .pt(px(6.))
        .border_b_1()
        .border_color(t::c(0.1))
        .child(nt_kit::tabs(
            "page-tabs",
            &names,
            p.tab,
            cx.listener(|p, i: &usize, _, cx| {
                p.tab = *i;
                p.picked = None;
                cx.notify();
            }),
        ))
        .child(div().flex_1())
        .when(!demo, |d| d.child(refresh));
    let body = match p.tab {
        0 => overview(p, cx),
        _ => news(p, cx),
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(tabs)
        .child(div().flex_1().min_h(px(0.)).flex().flex_col().child(body))
        .into_any_element()
}
