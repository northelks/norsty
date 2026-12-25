//! The Market's right side (⌘J hides it): the open stock in figures, our position in it,
//! what the strategy on paper thinks of it and holds besides, the newest headlines, and the
//! account. A click opens the stock, the position or the strategy.

use gpui::{AnyElement, Context, Hsla, div, prelude::*, px, relative};
use norsty_ui::format::fmt_px;
use norsty_ui::theme::{self as t, big, cap, num};
use norsty_ui::{kv, section, spark};

use super::Market;
use crate::data::{Bar, Quote};

/// Trading days in a year, a quarter, a month and a week.
const SPANS: [(&str, usize); 4] = [("1W", 5), ("1M", 21), ("3M", 63), ("1Y", 252)];
const HEADLINES: usize = 5;

/// Where `now` stands between `low` and `high`: a line with a mark on it, the ends named.
fn range(name: &'static str, low: f64, now: f64, high: f64) -> gpui::Div {
    let at = if high > low { ((now - low) / (high - low)).clamp(0.0, 1.0) as f32 } else { 0.5 };
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .flex()
                .justify_between()
                .child(num(fmt_px(low), 10.0, t::text_a(0.75)))
                .child(cap(name, 8.5, t::faint()))
                .child(num(fmt_px(high), 10.0, t::text_a(0.75))),
        )
        .child(
            div()
                .relative()
                .h(px(6.))
                .child(div().absolute().top(px(2.5)).w_full().h(px(1.)).bg(t::c(0.3)))
                .child(
                    div()
                        .absolute()
                        .left(relative(at))
                        .ml(px(-1.5))
                        .w(px(3.))
                        .h_full()
                        .bg(t::acc_hi()),
                ),
        )
}

/// Pairs in two columns.
fn pairs(items: Vec<(&'static str, String, Hsla)>) -> gpui::Div {
    div().flex().flex_wrap().gap_y(px(8.)).children(
        items.into_iter().map(|(name, value, c)| div().w(relative(0.5)).child(kv(name, value, c))),
    )
}

/// The days with the price now as the last one.
fn closes(daily: &[Bar], now: f64) -> Vec<f64> {
    let mut closes: Vec<f64> = daily.iter().map(|bar| bar.c).collect();
    if now > 0.0
        && let Some(last) = closes.last_mut()
    {
        *last = now;
    }
    closes
}

/// How the price moved over a week, a month, a quarter and a year.
fn moves(closes: &[f64]) -> gpui::Div {
    let over = |days: usize| {
        let before = closes.len().checked_sub(days + 1).and_then(|i| closes.get(i))?;
        (*before > 0.0).then(|| closes.last().map(|now| now / before - 1.0)).flatten()
    };
    div().flex().gap(px(6.)).children(SPANS.map(|(name, days)| {
        let moved = over(days);
        let colour = moved.map_or_else(t::faint, t::updown);
        div()
            .flex_1()
            .py(px(4.))
            .flex()
            .flex_col()
            .items_center()
            .bg(t::alpha(colour, 0.09))
            .child(cap(name, 8.5, t::faint()))
            .child(num(moved.map_or_else(|| "—".to_owned(), |m| t::pct(m, 1)), 11.0, colour))
    }))
}

/// The stock now: its price, the day, the year.
fn stock(name: &str, quote: &Quote, daily: &[Bar]) -> gpui::Div {
    let closes = closes(daily, quote.px);
    let year = &daily[daily.len().saturating_sub(252)..];
    let low = year.iter().map(|b| b.l).fold(quote.px, f64::min);
    let high = year.iter().map(|b| b.h).fold(quote.px, f64::max);
    let days = &year[year.len().saturating_sub(20)..];
    let usual = days.iter().map(|b| b.v).fold(0.0, |all, v| all + v) / days.len().max(1) as f64;
    let spread = quote.ask - quote.bid;
    let or_none = |good: bool, text: String| if good { text } else { "—".to_owned() };
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(big(quote.s.clone(), 20.0, t::acc_hi()))
                        .child(t::body(name.to_owned(), 11.0, t::text_a(0.65))),
                )
                .child(spark(
                    closes[closes.len().saturating_sub(63)..].to_vec(),
                    t::updown(quote.chg()),
                    90.,
                    30.,
                )),
        )
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(10.))
                .child(num(fmt_px(quote.px), 24.0, t::text()))
                .child(num(t::pct(quote.chg(), 2), 13.0, t::updown(quote.chg())))
                .child(num(t::sign(quote.px - quote.prev, 2), 11.0, t::updown(quote.chg()))),
        )
        .child(moves(&closes))
        .when(quote.high > 0.0, |d| d.child(range("DAY", quote.low, quote.px, quote.high)))
        .when(!year.is_empty(), |d| d.child(range("YEAR", low, quote.px, high)))
        .child(pairs(vec![
            ("open", or_none(quote.open > 0.0, fmt_px(quote.open)), t::text()),
            ("closed before at", or_none(quote.prev > 0.0, fmt_px(quote.prev)), t::text()),
            (
                "bid × ask",
                or_none(
                    quote.bid > 0.0 && quote.ask > 0.0,
                    format!("{} × {}", fmt_px(quote.bid), fmt_px(quote.ask)),
                ),
                t::text(),
            ),
            (
                "spread",
                or_none(
                    quote.bid > 0.0 && spread >= 0.0,
                    format!("{:.1} bp", spread / quote.px.max(0.01) * 1e4),
                ),
                t::text(),
            ),
            ("volume", or_none(quote.volume > 0.0, t::short(quote.volume)), t::text()),
            ("usual volume", or_none(usual > 0.0, t::short(usual)), t::text()),
        ]))
}

impl Market {
    /// Our position in the open stock.
    fn held(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let h = self.hub(cx);
        let p = h.world.positions.iter().find(|p| p.s == h.symbol)?;
        let now = h.world.px(&p.s);
        let pl = h.world.pl(p);
        let to = |level: f64| {
            if level > 0.0 && now > 0.0 {
                format!("{} · {}", fmt_px(level), t::pct(level / now - 1.0, 1))
            } else {
                "—".to_owned()
            }
        };
        let symbol = p.s.clone();
        Some(
            div()
                .id("side-position")
                .cursor_pointer()
                .hover(|d| d.opacity(0.85))
                .on_click(move |_, w, cx| {
                    crate::shell::open_detail(cx, "position", &symbol, w);
                })
                .child(section("Our position"))
                .child(
                    div()
                        .py(px(8.))
                        .flex()
                        .items_end()
                        .gap(px(10.))
                        .child(num(t::money(pl, true), 18.0, t::updown(pl)))
                        .child(num(format!("{} at {}", p.qty, fmt_px(p.avg)), 11.0, t::dim())),
                )
                .child(pairs(vec![
                    ("worth", t::money(h.world.mv(p), false), t::text()),
                    (
                        "of the account",
                        format!("{:.1}%", h.world.mv(p) / h.world.equity().max(1.0) * 100.0),
                        t::text(),
                    ),
                    ("stop", to(p.stop), t::down_c()),
                    ("target", to(p.target), t::up_c()),
                ]))
                .into_any_element(),
        )
    }

    /// What the strategy on paper thinks of the open stock, and what it holds.
    fn strategy(&self, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub(cx);
        let sym = h.symbol.clone();
        let trading = h.views.trading();
        let plan = h.views.paper.as_ref().and_then(|p| p.plan.as_ref());
        let name = plan
            .map(|plan| plan.strategy.clone())
            .or_else(|| h.views.on_paper())
            .unwrap_or_else(|| "no strategy on paper".to_owned());
        let decided = plan.map(|plan| plan.decided);
        let choice = plan.and_then(|plan| plan.choices.iter().find(|c| c.symbol == sym)).cloned();
        let held: Vec<(String, f64, f64)> = plan
            .into_iter()
            .flat_map(|plan| &plan.choices)
            .filter(|c| c.weight > 0.0)
            .map(|c| {
                let moved = h.world.quote(&c.symbol).map_or(0.0, Quote::chg);
                (c.symbol.clone(), c.weight, moved)
            })
            .collect();
        let most = held.iter().map(|(_, weight, _)| *weight).fold(0.01, f64::max);
        let (word, colour, why) = match &choice {
            Some(c) if c.weight > 0.0 => {
                (format!("HOLDS {sym} · {:.1}%", c.weight * 100.0), t::up_c(), c.why.clone())
            }
            Some(c) => (format!("LEFT {sym}"), t::dim(), c.why.clone()),
            None if decided.is_some() => {
                (format!("{sym} IS NOT IN ITS GROUP"), t::dim(), String::new())
            }
            None => ("NO DECISION YET".to_owned(), t::dim(), String::new()),
        };
        let open = plan.map(|plan| plan.strategy.clone());
        div()
            .child(section("The strategy on it"))
            .child(
                div()
                    .id("side-strategy")
                    .py(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .cursor_pointer()
                    .hover(|d| d.opacity(0.85))
                    .on_click(move |_, w, cx| match &open {
                        Some(name) => crate::shell::open_strategy(cx, name, w),
                        None => crate::shell::run_with(cx, "strategies", w),
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(num(name, 12.0, t::mvp()))
                            .child(div().flex_1())
                            .child(cap(
                                if trading { "PAPER · ON" } else { "PAPER · OFF" },
                                9.0,
                                if trading { t::up_c() } else { t::faint() },
                            )),
                    )
                    .child(cap(word, 11.0, colour))
                    .when(!why.is_empty(), |d| d.child(t::body(why, 11.5, t::text_a(0.8))))
                    .children(decided.map(|at| {
                        num(format!("decided at the close of {}", t::date(at)), 9.5, t::faint())
                    })),
            )
            .when(!held.is_empty(), |d| {
                d.child(cap(format!("IT HOLDS · {}", held.len()), 9.0, t::dim()))
            })
            .children(held.into_iter().enumerate().map(|(i, (symbol, weight, moved))| {
                let (on, open) = (symbol == sym, symbol.clone());
                div()
                    .id(("held", i))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .py(px(3.))
                    .cursor_pointer()
                    .hover(|d| d.bg(t::c(0.06)))
                    .on_click(cx.listener(move |m, _, _, cx| {
                        m.hub.update(cx, |h, cx| h.set_symbol(&open, cx));
                    }))
                    .child(div().w(px(52.)).flex_shrink_0().child(num(
                        symbol,
                        11.0,
                        if on { t::mvp() } else { t::text() },
                    )))
                    .child(
                        div().flex_1().h(px(4.)).bg(t::c(0.08)).child(
                            div()
                                .h_full()
                                .w(relative((weight / most) as f32))
                                .bg(t::alpha(t::mvp(), if on { 0.9 } else { 0.45 })),
                        ),
                    )
                    .child(num(format!("{:.1}%", weight * 100.0), 10.0, t::dim()))
                    .child(div().w(px(56.)).flex_shrink_0().flex().justify_end().child(num(
                        t::pct(moved, 1),
                        10.0,
                        t::updown(moved),
                    )))
            }))
            .into_any_element()
    }

    /// The newest headlines about the open stock.
    fn headlines(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let h = self.hub(cx);
        let mut news = h.world.news_for(&h.symbol);
        news.sort_by_key(|n| std::cmp::Reverse(n.t));
        if news.is_empty() {
            return None;
        }
        let symbol = h.symbol.clone();
        Some(
            div()
                .id("side-news")
                .cursor_pointer()
                .on_click(move |_, w, cx| crate::shell::open_company(cx, &symbol, w))
                .child(section("In the news"))
                .children(news.into_iter().take(HEADLINES).map(|n| {
                    div()
                        .py(px(5.))
                        .border_b_1()
                        .border_color(t::c(0.05))
                        .child(t::body(n.headline.clone(), 11.5, t::text_a(0.85)))
                        .child(num(format!("{} · {}", n.source, t::ago(n.t)), 9.5, t::faint()))
                }))
                .into_any_element(),
        )
    }

    /// The paper account in short: how much of it is in stocks.
    fn purse(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let h = self.hub(cx);
        h.world.acct.as_ref()?;
        let a = h.world.account();
        let busy = (a.gross / a.equity.max(1.0)).clamp(0.0, 1.0);
        Some(
            div()
                .child(section("The paper account"))
                .child(
                    div()
                        .pt(px(8.))
                        .flex()
                        .items_end()
                        .gap(px(10.))
                        .child(num(t::money(a.equity, false), 16.0, t::text()))
                        .child(num(
                            format!("{} today", t::money(a.day_pl, true)),
                            11.0,
                            t::updown(a.day_pl),
                        )),
                )
                .child(
                    div()
                        .mt(px(8.))
                        .h(px(6.))
                        .bg(t::c(0.1))
                        .child(div().h_full().w(relative(busy as f32)).bg(t::mvp())),
                )
                .child(
                    div()
                        .pt(px(4.))
                        .flex()
                        .justify_between()
                        .child(num(format!("{:.0}% in stocks", busy * 100.0), 10.0, t::mvp()))
                        .child(num(format!("{} in cash", t::money(a.cash, false)), 10.0, t::dim())),
                )
                .into_any_element(),
        )
    }

    pub(super) fn side(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub(cx);
        let name = h.world.symbol(&h.symbol).map(|s| s.name.clone()).unwrap_or_default();
        let quote = h.world.quote(&h.symbol).map(|q| stock(&name, q, h.world.daily(&h.symbol)));
        let (held, news, purse) = (self.held(cx), self.headlines(cx), self.purse(cx));
        let strategy = self.strategy(cx);
        div()
            .id("market-side")
            .w(px(340.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pl(px(14.))
            .pr(px(4.))
            .border_l_1()
            .border_color(t::c(0.08))
            .overflow_y_scroll()
            .children(quote)
            .children(held)
            .child(strategy)
            .children(news)
            .children(purse)
            .into_any_element()
    }
}
