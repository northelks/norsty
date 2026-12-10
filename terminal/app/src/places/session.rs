//! The market's day (2026-12-01; a click on the clock in the status line): New York's time,
//! the day's sessions on one line from 04:00 to 20:00 with the one we are in lit and a mark
//! at now, each session's hours with how long until it starts or ends, the time to the next
//! regular open, and the next trading days with their holidays and early closes.

use gpui::{AnyElement, Context, Window, div, prelude::*, px, relative};
use nt_data::cal;
use nt_kit::theme::{self as t, big, cap, num};

use super::page::Page;

fn hm(m: i64) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

fn left(secs: i64) -> String {
    let s = secs.max(0);
    if s >= 86_400 {
        format!("{}d {:02}:{:02}:{:02}", s / 86_400, s / 3600 % 24, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    }
}

/// The next regular open after `now` (epoch seconds).
fn next_open(now: i64) -> i64 {
    let mut d = cal::ny_day(now);
    loop {
        let open = cal::ny_at(d, 9, 30);
        if cal::is_trading(d) && open > now {
            return open;
        }
        d += 1;
    }
}

pub fn session(_p: &mut Page, _w: &mut Window, _cx: &mut Context<Page>) -> AnyElement {
    let now = nt_data::now();
    let day = cal::ny_day(now);
    let minute = cal::ny_minute(now);
    let secs = (now + cal::NY_OFFSET).rem_euclid(60);
    let trading = cal::is_trading(day);
    let close = if cal::is_early(day) { 13 * 60 } else { 16 * 60 };
    let sess = cal::session(now);
    let (y, m, d) = cal::civil(day);
    let weekday = cal::WEEKDAYS[cal::weekday(day) as usize % 7];
    // The sessions of the day: (name, from, to in NY minutes, colour, the session).
    let parts = [
        ("PRE-MARKET", 4 * 60, 9 * 60 + 30, t::acc(), cal::Session::Pre),
        ("REGULAR", 9 * 60 + 30, close, t::up_c(), cal::Session::Regular),
        ("AFTER HOURS", close, 20 * 60, t::info(), cal::Session::Post),
    ];
    let (span0, span1) = (4 * 60, 20 * 60);
    let frac = |m: i64| ((m - span0) as f32 / (span1 - span0) as f32).clamp(0.0, 1.0);
    let now_secs = minute * 60 + secs;
    let bar = div()
        .relative()
        .h(px(34.))
        .w_full()
        .bg(t::c(0.04))
        .children(parts.iter().map(|(name, a, b, c, s)| {
            let on = trading && sess == *s;
            div()
                .absolute()
                .top_0()
                .h_full()
                .left(relative(frac(*a)))
                .w(relative(frac(*b) - frac(*a)))
                .bg(t::alpha(
                    *c,
                    if on {
                        0.45
                    } else if trading {
                        0.14
                    } else {
                        0.06
                    },
                ))
                .border_l_1()
                .border_color(t::bg0())
                .flex()
                .items_center()
                .justify_center()
                .child(cap(*name, 9.0, if on { t::text() } else { t::text_a(0.55) }))
        }))
        .when((span0..span1).contains(&minute), |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(-4.))
                    .h(px(42.))
                    .w(px(2.))
                    .left(relative(frac(minute)))
                    .bg(t::acc_hi()),
            )
        });
    let ticks = div().relative().h(px(14.)).w_full().children(
        [4, 6, 8, 10, 12, 14, 16, 18, 20].into_iter().map(|h| {
            div().absolute().left(relative(frac(h * 60))).child(num(
                format!("{h:02}"),
                9.5,
                t::faint(),
            ))
        }),
    );
    let rows = parts.iter().map(|(name, a, b, c, s)| {
        let on = trading && sess == *s;
        let state = if !trading {
            "no session today".to_string()
        } else if on {
            format!("ends in {}", left(b * 60 - now_secs))
        } else if now_secs < a * 60 {
            format!("starts in {}", left(a * 60 - now_secs))
        } else {
            "over".to_string()
        };
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(10.))
            .py(px(6.))
            .border_l_2()
            .border_color(if on { *c } else { t::alpha(*c, 0.0) })
            .when(on, |d| d.bg(t::alpha(*c, 0.1)))
            .child(div().size(px(8.)).rounded_full().bg(if on { *c } else { t::alpha(*c, 0.4) }))
            .child(div().w(px(130.)).child(cap(*name, 10.5, if on { t::text() } else { t::dim() })))
            .child(div().w(px(130.)).child(num(
                format!("{} – {}", hm(*a), hm(*b)),
                12.0,
                t::text_a(0.85),
            )))
            .child(num(state, 11.5, if on { *c } else { t::text_a(0.6) }))
    });
    let open_at = next_open(now);
    let to_open = open_at - now;
    let upcoming: Vec<AnyElement> = (1..=10)
        .map(|k| day + k)
        .filter(|x| cal::weekday(*x) < 5)
        .take(6)
        .map(|x| {
            let holiday =
                cal::holidays(cal::civil(x).0).into_iter().find(|(h, _)| *h == x).map(|(_, n)| n);
            let (text, c) = match holiday {
                Some(n) => (format!("closed · {n}"), t::alert()),
                None if cal::is_early(x) => ("early close 13:00".to_string(), t::acc()),
                None => ("09:30 – 16:00".to_string(), t::text_a(0.7)),
            };
            div()
                .flex()
                .gap(px(12.))
                .child(div().w(px(150.)).child(num(
                    format!("{} {}", cal::WEEKDAYS[cal::weekday(x) as usize % 7], cal::fmt_day(x)),
                    11.5,
                    t::text_a(0.8),
                )))
                .child(num(text, 11.5, c))
                .into_any_element()
        })
        .collect();
    let phase = match sess {
        cal::Session::Regular => ("THE MARKET IS OPEN", t::up_c()),
        cal::Session::Pre => ("PRE-MARKET", t::acc()),
        cal::Session::Post => ("AFTER HOURS", t::info()),
        cal::Session::Closed => ("CLOSED", t::dim()),
    };
    div()
        .id("session")
        .size_full()
        .overflow_y_scroll()
        .p(px(18.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(18.))
                .child(big(format!("{:02}:{:02}:{secs:02}", minute / 60, minute % 60), 40.0, t::text()))
                .child(div().flex().flex_col().pb(px(6.)).child(cap(phase.0, 12.0, phase.1)).child(num(format!("New York · {weekday} {d} {} {y}", cal::MONTHS[m as usize - 1]), 11.0, t::dim())))
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .pb(px(4.))
                        .child(cap(if sess == cal::Session::Regular { "THE NEXT OPEN" } else { "UNTIL THE OPEN" }, 9.5, t::faint()))
                        .child(num(left(to_open), 20.0, if sess == cal::Session::Regular { t::text_a(0.6) } else { t::acc_hi() }))
                        .child(num(format!("{} 09:30", cal::fmt_day(cal::ny_day(open_at))), 10.5, t::faint())),
                ),
        )
        .child(div().flex().flex_col().gap(px(4.)).child(bar).child(ticks))
        .child(div().flex().flex_col().gap(px(2.)).children(rows))
        .when(!trading, |d| d.child(t::body("No trading in New York today: a weekend or a holiday.", 11.5, t::alert())))
        .child(div().pt(px(4.)).child(cap("THE NEXT DAYS", 10.0, t::acc_hi())))
        .child(div().flex().flex_col().gap(px(3.)).children(upcoming))
        .child(t::body("Times are New York's. The free data plan streams IEX quotes in all three sessions; orders outside the regular session need extended-hours limit orders.", 10.5, t::faint()))
        .into_any_element()
}
