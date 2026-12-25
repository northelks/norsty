//! The company window (2026-11-30): what the company is (its name, industry, exchange
//! and address) and its filings from SEC EDGAR, and the company's own news. No
//! fundamentals: prices are the only input of the strategies (2026-12-09). Opening the window fetches the
//! profile from the local copy, or from SEC when it is older than twelve hours. Each tab's refresh sits at the right end of the tabs; while
//! it fetches, the loader is in the middle of the window (2026-12-01).

use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use norsty_market::time::ny_date;
use norsty_proto::data::{Company, Filing, News, NewsItem};
use norsty_proto::methods::{DataCompany, DataNews};
use norsty_proto::params;
use norsty_ui::Icon;
use norsty_ui::theme::{self as t, cap, num};
use norsty_ui::{fact, section};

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

fn profile(symbol: &str, refresh: bool) -> params::Company {
    params::Company { symbol: symbol.to_owned(), refresh }
}

fn latest(symbol: &str, refresh: bool) -> params::Stored {
    params::Stored { symbol: symbol.to_owned(), limit: Some(150), refresh }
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
                .child(norsty_ui::empty(format!("No {what}"), e.to_string()))
                .into_any_element(),
        );
    }
    p.busy(name).then(|| {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(norsty_ui::candle_loader(
                SharedString::from(format!("load-{name}")),
                None,
                64.0,
                Some(format!("Fetching the {what}…")),
            ))
            .into_any_element()
    })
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
    let answer = p.read::<Company>("company");
    if let Some(w) = wait(p, "company", "company profile") {
        return w;
    }
    let Some(v) = answer else {
        return div().into_any_element();
    };
    let s = |field: &Option<String>| field.clone().unwrap_or_default();
    let list = |field: &Option<Vec<String>>| field.as_ref().map_or(String::new(), |a| a.join(", "));
    let fy = s(&v.fiscal_year_end);
    let filings: Vec<Filing> = v.filings.clone();
    let sym = sym_of(p);
    let h = p.h(cx);
    let q = h.world.quote(&sym).cloned().unwrap_or_default();
    let closes: Vec<f64> = h.world.daily(&sym).iter().rev().take(250).rev().map(|b| b.c).collect();
    let year_chg = match (closes.first(), closes.last()) {
        (Some(a), Some(b)) if *a > 0.0 => Some(b / a - 1.0),
        _ => None,
    };
    let chg = if q.prev > 0.0 { q.px / q.prev - 1.0 } else { 0.0 };
    let line = |k: &str, val: String| fact(k.to_owned(), val, t::text_a(0.88));
    let industry = s(&v.industry);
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
                            .child(t::body(s(&v.name), 16.0, t::text()))
                            .child(num(
                                format!(
                                    "{} · {}",
                                    list(&v.exchanges),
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
                            .child(num(format!("{} today", t::pct(chg, 2)), 11.0, t::updown(chg))),
                    ),
            )
            .when(closes.len() > 2, |d| {
                d.child(div().h(px(64.)).child(norsty_ui::spark(
                    closes.clone(),
                    t::updown(year_chg.unwrap_or(0.0)),
                    1000.0,
                    64.0,
                )))
                .child(num(
                    format!("a year of closes · {}", year_chg.map_or("—".into(), |c| t::pct(c, 1))),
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
                            .child(line("Industry", format!("{industry} (SIC {})", s(&v.sic))))
                            .child(line("Tickers", list(&v.tickers)))
                            .child(line("Incorporated", s(&v.state)))
                            .child(line("CIK", v.cik.to_string()))
                            .child(line(
                                "Fiscal year ends",
                                if fy.len() == 4 {
                                    format!("{}/{}", &fy[..2], &fy[2..])
                                } else {
                                    fy
                                },
                            ))
                            .child(line("Latest report", s(&v.last_report))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(line("Address", v.address.clone()))
                            .child(line("Phone", s(&v.phone)))
                            .child(line(
                                "Website",
                                if s(&v.website).is_empty() { "—".into() } else { s(&v.website) },
                            )),
                    ),
            )
            .child(section(format!("Filings · {}", filings.len())))
            .child(div().flex().flex_col().children(filings.into_iter().enumerate().map(
                |(i, f)| {
                    let url = f.url.clone();
                    let form = f.form.clone();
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
                        .child(div().w(px(90.)).child(num(f.filed.clone(), 11.0, t::dim())))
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
                            f.description.unwrap_or_default(),
                            11.0,
                            t::text_a(0.8),
                        )))
                        .child(norsty_ui::icon(Icon::Link, 10.0, t::faint()))
                        .on_click(move |_, _, _| open_url(&url))
                },
            ))),
    )
}

fn news(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let sym = sym_of(p);
    p.fetch_once::<DataNews>("news", &latest(&sym, false), cx);
    let answer = p.read::<News>("news");
    if let Some(w) = wait(p, "news", "news") {
        return w;
    }
    let sym = sym_of(p);
    let mine: Vec<NewsItem> = answer
        .map(|news| news.items.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|n| n.symbols.as_ref().is_some_and(|a| a.contains(&sym) && a.len() <= 4))
        .collect();
    if mine.is_empty() {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(norsty_ui::empty(
                "No news of its own",
                "the last two weeks; older months: Settings → Data → Download → News",
            ))
            .into_any_element();
    }
    let today = ny_date(crate::data::now());
    let group = |tm: i64| match (today - ny_date(tm)).get_days() {
        0 => "TODAY".to_string(),
        1 => "YESTERDAY".to_string(),
        2..=6 => "THIS WEEK".to_string(),
        _ => t::date(tm).to_uppercase(),
    };
    let mut rows: Vec<AnyElement> = Vec::new();
    let mut last = String::new();
    for (i, n) in mine.into_iter().enumerate() {
        let at = n.time;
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
        let url = n.url.clone().unwrap_or_default();
        let others: Vec<String> =
            n.symbols.iter().flatten().filter(|s| **s != sym).cloned().collect();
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
                                        n.source.as_deref().unwrap_or("").to_uppercase(),
                                        8.5,
                                        t::text_a(0.6),
                                    ),
                                ))
                                .children((!others.is_empty()).then(|| {
                                    num(format!("also {}", others.join(" ")), 9.5, t::faint())
                                })),
                        )
                        .child(t::body(n.headline.clone().unwrap_or_default(), 13.0, t::text()))
                        .when_some(n.summary.clone().filter(|s| !s.is_empty()), |d, summary| {
                            d.child(t::body(summary, 11.0, t::text_a(0.65)))
                        }),
                )
                .child(norsty_ui::icon(Icon::Link, 10.0, t::faint()))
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
        p.fetch::<DataCompany>("company", &profile(&sym, false), cx);
    }
    let names: Vec<SharedString> =
        ["OVERVIEW", "NEWS"].iter().map(|s| SharedString::from(*s)).collect();
    // The tab's refresh at the right end of the tabs, lightly lit.
    let (job, label) = match p.tab {
        0 => ("company", "Ask SEC again"),
        _ => ("news", "Refresh"),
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
        .child(norsty_ui::icon(Icon::Restore, 11.0, t::acc_hi()))
        .child(cap(if busy { "Fetching…" } else { label }, 9.5, t::acc_hi()))
        .on_click(cx.listener(move |p, _, _, cx| {
            if p.busy(job) {
                return;
            }
            p.forget(job);
            match p.tab {
                0 => p.fetch::<DataCompany>(job, &profile(&sym, true), cx),
                _ => p.fetch::<DataNews>(job, &latest(&sym, true), cx),
            }
        }));
    let tabs = div()
        .flex()
        .items_end()
        .px(px(12.))
        .pt(px(6.))
        .border_b_1()
        .border_color(t::c(0.1))
        .child(norsty_ui::tabs(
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
