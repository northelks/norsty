//! Market breadth (plan B10, chapter 9; Agents → Studies): the share of the universe's
//! members that are bullish by the chapter's three measures, a day a point on a 0 to 100
//! scale with its 30, 50 and 70 lines (`research.breadth`). The universe is today's, so
//! every line is marked survivorship-biased: members that left the market are missing.

use gpui::{AnyElement, Context, Hsla, div, prelude::*, px};
use nt_data::proto::research::Breadth;
use nt_kit::hud::{Label, dashed, origin, paint, poly};
use nt_kit::theme::{self as t, MONO, cap, num};

use super::page::Page;

/// The newest days the plot shows.
const DAYS: u64 = 750;

/// The zone a breadth value is in, as the chapter reads it.
fn zone(value: f64) -> (&'static str, Hsla) {
    if value >= 70.0 {
        ("OVERBOUGHT", t::alert())
    } else if value >= 50.0 {
        ("BULL", t::up_c())
    } else if value >= 30.0 {
        ("BEAR", t::down_c())
    } else {
        ("OVERSOLD", t::info())
    }
}

fn plot(series: Vec<(Vec<Option<f64>>, Hsla)>) -> impl IntoElement {
    paint(move |b, w, cx| {
        let (x, y, wd, h) = origin(&b);
        let pw = wd - 40.0;
        let yv = |v: f64| y + h - (v / 100.0) as f32 * h;
        for level in [30.0, 50.0, 70.0] {
            dashed(
                w,
                (x, yv(level)),
                (x + pw, yv(level)),
                1.0,
                t::c(if level == 50.0 { 0.3 } else { 0.15 }),
            );
            Label::new(w, format!("{level:.0}"), 9.5, t::text_a(0.6), MONO).paint(
                w,
                cx,
                x + pw + 6.0,
                yv(level) - 6.0,
            );
        }
        for (values, colour) in &series {
            let n = values.len().max(2) - 1;
            let points: Vec<(f32, f32)> = values
                .iter()
                .enumerate()
                .filter_map(|(i, v)| v.map(|v| (x + i as f32 / n as f32 * pw, yv(v))))
                .collect();
            poly(w, &points, 1.3, *colour);
        }
    })
    .size_full()
}

pub fn breadth(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    if p.got("breadth").is_none() && !p.busy("breadth") && p.failed("breadth").is_none() {
        let rx = crate::feed::call(
            crate::hub::Store::Demo,
            "research.breadth",
            serde_json::json!({ "days": DAYS }),
        );
        p.fetch_rx("breadth", rx, cx);
    }
    let answer = p.read::<Breadth>("breadth");
    if let Some(e) = p.failed("breadth") {
        return cap(e.to_owned(), 11.0, t::down_c()).into_any_element();
    }
    let Some(v) = answer else {
        return cap("reading every member's chart…", 11.0, t::dim()).into_any_element();
    };
    if v.members == 0 {
        return nt_kit::empty("No members", "the store holds no daily bars yet").into_any_element();
    }
    let lines = [
        ("BULLISH %", &v.bullish_percent, t::acc_hi()),
        ("BULLISH TREND %", &v.bullish_trend_percent, t::agent()),
        ("X-COLUMN %", &v.x_column_percent, t::info()),
    ];
    let legend = div().flex().gap(px(16.)).children(lines.iter().map(|(name, values, colour)| {
        let last = values.iter().rev().find_map(|v| *v);
        let (word, zone_colour) = last.map_or(("—", t::faint()), zone);
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().w(px(10.)).h(px(2.)).bg(*colour))
            .child(cap(*name, 9.0, t::dim()))
            .child(num(last.map_or_else(|| "—".to_owned(), |l| format!("{l:.0}")), 11.0, t::text()))
            .child(cap(word, 8.5, zone_colour))
    }));
    let span = match (v.time.first(), v.time.last()) {
        (Some(a), Some(z)) => format!("{} to {}", t::date(*a), t::date(*z)),
        _ => String::new(),
    };
    div()
        .size_full()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(cap(
            format!(
                "BREADTH OF OUR UNIVERSE · {} MEMBERS · {}% BOX × 3 · {span} · SURVIVORSHIP-BIASED: TODAY'S MEMBERS ONLY, THE LINE LEANS BULLISH",
                v.members, v.box_pct
            ),
            9.5,
            t::dim(),
        ))
        .child(legend)
        .child(
            div().flex_1().min_h(px(200.)).child(plot(
                lines.iter().map(|(_, values, colour)| ((*values).clone(), *colour)).collect(),
            )),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::zone;

    #[test]
    fn the_zones_are_the_chapters() {
        let names: Vec<&str> =
            [80.0, 70.0, 69.9, 50.0, 49.9, 30.0, 29.9].iter().map(|v| zone(*v).0).collect();
        assert_eq!(names, ["OVERBOUGHT", "OVERBOUGHT", "BULL", "BULL", "BEAR", "BEAR", "OVERSOLD"]);
    }
}
