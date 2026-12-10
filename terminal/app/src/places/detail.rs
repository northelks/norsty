//! The windows of a position, an order and the agents on a symbol (2026-11-30): the
//! account's facts and, under them, what the agents decided on the symbol and why, from
//! their journals (`norsty data decisions`), newest first.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use nt_data::OrderStatus;
use nt_kit::theme::{self as t, cap, num};
use serde_json::Value;

use super::Arg;
use super::page::{Page, scroll};

fn id_of(p: &Page) -> String {
    match &p.arg {
        Some(Arg::Symbol(s)) => s.clone(),
        _ => String::new(),
    }
}

/// The reason of a journal row in words: what it says why, else the decision itself.
fn reason(r: &Value) -> String {
    for k in ["why", "reason", "text", "note", "answer"] {
        if let Some(s) = r[k].as_str().filter(|s| !s.is_empty()) {
            return s.to_string();
        }
    }
    if let Some(d) = r["decision"].as_object() {
        return d
            .iter()
            .map(|(k, v)| {
                format!("{k}: {}", v.as_str().map_or_else(|| v.to_string(), str::to_string))
            })
            .collect::<Vec<_>>()
            .join(" · ");
    }
    r.to_string().chars().take(240).collect()
}

/// The agents' rows on `sym`, asked once; `around` keeps those within a day of a moment.
fn decisions(p: &mut Page, sym: &str, around: Option<i64>, cx: &mut Context<Page>) -> AnyElement {
    if p.got("decisions").is_none()
        && !p.busy("decisions")
        && p.failed("decisions").is_none()
        && !sym.is_empty()
    {
        p.fetch(
            "decisions",
            vec!["decisions".into(), sym.to_string(), "--limit".into(), "300".into()],
            cx,
        );
    }
    let rows: Vec<Value> =
        p.got("decisions").and_then(|v| v["rows"].as_array().cloned()).unwrap_or_default();
    let rows: Vec<Value> = match around {
        Some(t0) => rows
            .into_iter()
            .filter(|r| (r["at"].as_f64().unwrap_or(0.0) as i64 - t0).abs() <= 86_400)
            .collect(),
        None => rows,
    };
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(cap(
            format!("WHY: THE AGENTS' DECISIONS ON {sym} · {}", rows.len()),
            10.5,
            t::acc_hi(),
        ))
        .when(p.busy("decisions"), |d| d.child(num("reading the journals…", 10.5, t::faint())))
        .when(!p.busy("decisions") && rows.is_empty(), |d| {
            d.child(t::body(
                if around.is_some() {
                    "No agent wrote about it within a day of this moment."
                } else {
                    "No agent has written about this symbol yet."
                },
                11.0,
                t::faint(),
            ))
        })
        .children(rows.into_iter().map(|r| {
            let at = r["at"].as_f64().unwrap_or(0.0) as i64;
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .py(px(4.))
                .border_b_1()
                .border_color(t::c(0.06))
                .child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(num(format!("{} {}", t::date(at), t::hm(at)), 10.0, t::faint()))
                        .child(num(r["agent"].as_str().unwrap_or("").to_string(), 11.0, t::agent()))
                        .child(cap(r["kind"].as_str().unwrap_or("").to_uppercase(), 9.0, t::acc())),
                )
                .child(t::body(reason(&r), 11.5, t::text_a(0.85)))
        }))
        .into_any_element()
}

/// The stop, the entry, the price now and the target on one scale (the position window of
/// 2026-11-26, after the Flutter one): the profit now between the entry and now, the risk
/// from now to the stop and the reward from now to the target under it. A missing stop or
/// target leaves its end out.
fn scale(stop: Option<f64>, avg: f64, last: f64, target: Option<f64>, money: f64) -> AnyElement {
    let up = (last - avg) * money >= 0.0;
    let reach = profit_reach(stop, avg, last, target, money.signum());
    nt_kit::hud::paint(move |b, w, cx| {
        use nt_kit::hud::{Label, hline, rect, vline};
        use nt_kit::theme::MONO;
        let (x, y, wd, _h) = nt_kit::hud::origin(&b);
        let pts = [Some(avg), Some(last), stop, target, Some(reach)];
        let lo = pts.iter().flatten().copied().fold(f64::MAX, f64::min);
        let hi = pts.iter().flatten().copied().fold(f64::MIN, f64::max);
        let pad = 60.0f32.min(wd / 6.0);
        let xo = |v: f64| x + pad + ((v - lo) / (hi - lo).max(1e-9)) as f32 * (wd - 2.0 * pad);
        let yb = y + 36.0;
        let mut marks: Vec<(f64, String, &str, gpui::Hsla, f32)> = vec![
            (avg, format!("entry {}", fmt_px(avg)), "", t::text_a(0.8), 0.5),
            (last, format!("now {}", fmt_px(last)), "", t::text(), 0.5),
        ];
        if let Some(v) = stop {
            marks.insert(0, (v, format!("SL {}", fmt_px(v)), "stop", t::down_c(), 0.5));
        }
        if let Some(v) = target {
            marks.push((v, format!("TP {}", fmt_px(v)), "target", t::up_c(), 0.5));
        }
        // Labels over the line in two rows: each takes the first row where it overlaps
        // nothing (a name under a label takes the second row at its place).
        let mut rows: [Vec<(f32, f32)>; 2] = [Vec::new(), Vec::new()];
        let free = |row: &Vec<(f32, f32)>, a: f32, z: f32| {
            row.iter().all(|&(p, q)| z + 6.0 < p || a > q + 6.0)
        };
        let mut order: Vec<usize> = (0..marks.len()).collect();
        order.sort_by(|i, j| marks[*i].0.total_cmp(&marks[*j].0));
        for i in order {
            let (v, top, sub, c, anchor) = &marks[i];
            let l = Label::new(w, top.clone(), 10.5, *c, MONO);
            let lx = (xo(*v) - anchor * l.width()).clamp(x, x + wd - l.width());
            let (a, z) = (lx, lx + l.width());
            let row = if free(&rows[0], a, z) || !free(&rows[1], a, z) { 0 } else { 1 };
            rows[row].push((a, z));
            l.paint(w, cx, lx, y + 13.0 * row as f32);
            if !sub.is_empty() && row == 0 && free(&rows[1], a, z) {
                let l2 = Label::new(w, sub.to_string(), 9.0, t::text_a(0.45), MONO);
                rows[1].push((a, a + l2.width()));
                l2.paint(w, cx, lx, y + 13.0);
            }
        }
        hline(w, x + pad / 2.0, x + wd - pad / 2.0, yb, 3.0, t::c(0.12));
        // The two sides of the entry: the room to lose (to the stop) in red, the room to
        // make (to the target, or a reach of twice the risk) in green.
        let side = |from: f64, to: f64, c: gpui::Hsla| {
            let (p0, p1) = (xo(from).min(xo(to)), xo(from).max(xo(to)));
            (p0, (p1 - p0).max(1.0), c)
        };
        let loss_end = stop.unwrap_or(if money >= 0.0 { lo } else { hi });
        for (p0, len, c) in
            [side(loss_end, avg, t::down_c()), side(avg, target.unwrap_or(reach), t::up_c())]
        {
            rect(w, p0, yb - 4.0, len, 8.0, t::alpha(c, 0.5));
        }
        // What the position makes or loses at each price, in money.
        let span = (hi - lo) * money.abs();
        if span > 0.0 && money != 0.0 {
            let step = money_step(span, ((wd - 2.0 * pad) / 90.0).max(2.0));
            let first = ((lo - avg) * money.abs() / step).ceil() as i64;
            let last_k = ((hi - avg) * money.abs() / step).floor() as i64;
            for k in first..=last_k {
                let pl = k as f64 * step;
                let price = avg + pl / money;
                if price < lo - 1e-9 || price > hi + 1e-9 {
                    continue;
                }
                let px_at = xo(price);
                let c = if k == 0 {
                    t::text_a(0.5)
                } else if pl > 0.0 {
                    t::alpha(t::up_c(), 0.8)
                } else {
                    t::alpha(t::down_c(), 0.8)
                };
                vline(w, px_at, yb + 3.0, yb + 7.0, 1.0, c);
                let text = t::money(pl, k != 0);
                let l = Label::new(w, text, 9.0, c, MONO);
                l.paint(w, cx, (px_at - l.width() / 2.0).clamp(x, x + wd - l.width()), yb + 8.0);
            }
        }
        let (a, z) = (xo(avg).min(xo(last)), xo(avg).max(xo(last)));
        let pc = if up { t::up_c() } else { t::down_c() };
        // What is made or lost so far: solid and thicker than the zones under it.
        rect(w, a, yb - 6.0, (z - a).max(2.0), 12.0, pc);
        if let Some(v) = stop {
            vline(w, xo(v), yb - 8.0, yb + 8.0, 2.0, t::down_c());
        }
        if let Some(v) = target {
            vline(w, xo(v), yb - 8.0, yb + 8.0, 2.0, t::up_c());
        } else {
            // The green side ends at a reach, not a target: say so where a TP would stand.
            let l = Label::new(w, "no TP", 9.0, t::text_a(0.45), MONO);
            l.paint(w, cx, (xo(reach) - l.width() / 2.0).clamp(x, x + wd - l.width()), yb - 20.0);
        }
        vline(w, xo(avg), yb - 6.0, yb + 6.0, 1.5, t::text_a(0.8));
        rect(w, xo(last) - 2.0, yb - 10.0, 4.0, 20.0, t::text());
        let pl = (last - avg) * money;
        let plp = if avg > 0.0 { (last / avg - 1.0) * money.signum() } else { 0.0 };
        let l =
            Label::new(w, format!("{} ({})", t::money(pl, true), t::pct(plp, 2)), 10.5, pc, MONO);
        l.paint(w, cx, ((a + z) / 2.0 - l.width() / 2.0).max(x), yb + 24.0);
        let l =
            Label::new(w, if up { "profit now" } else { "loss now" }, 9.0, t::text_a(0.45), MONO);
        l.paint(w, cx, ((a + z) / 2.0 - l.width() / 2.0).max(x), yb + 37.0);
        let yr = yb + 64.0;
        for (end, word, sub, c) in
            [(stop, "risk", "now to SL", t::down_c()), (target, "reward", "now to TP", t::up_c())]
        {
            let Some(v) = end else { continue };
            let (p0, p1) = (xo(v).min(xo(last)), xo(v).max(xo(last)));
            hline(w, p0, p1, yr, 1.5, c);
            let mid = (p0 + p1) / 2.0;
            let l = Label::new(
                w,
                format!("{word} {}", t::money((v - last) * money, true)),
                10.0,
                c,
                MONO,
            );
            l.paint(w, cx, (mid - l.width() / 2.0).clamp(x, x + wd - l.width()), yr + 4.0);
            let l = Label::new(w, sub, 9.0, t::text_a(0.45), MONO);
            l.paint(w, cx, (mid - l.width() / 2.0).clamp(x, x + wd - l.width()), yr + 17.0);
        }
    })
    .h(px(if stop.is_some() || target.is_some() { 140. } else { 98. }))
    .w_full()
    .into_any_element()
}

/// How far the profit side of a position's scale reaches when it has no target: twice the
/// risk to the stop, at least half again the move so far, at least 2% of the entry.
pub(crate) fn profit_reach(
    stop: Option<f64>,
    avg: f64,
    last: f64,
    target: Option<f64>,
    direction: f64,
) -> f64 {
    if let Some(v) = target {
        return v;
    }
    let risk = stop.map_or(0.0, |s| (avg - s).abs());
    let moved = ((last - avg) * direction).max(0.0);
    let room = (2.0 * risk).max(1.5 * moved).max(avg.abs() * 0.02);
    avg + direction * room
}

/// A round step in money (1, 2 or 5 times a power of ten) that cuts `span` into about
/// `ticks` parts.
fn money_step(span: f64, ticks: f32) -> f64 {
    let raw = span / f64::from(ticks);
    let magnitude = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * magnitude).find(|s| *s >= raw).unwrap_or(raw)
}

fn fmt_px(v: f64) -> String {
    nt_charts::fmt_px(v)
}

/// A step of a story: a dot (filled when it is done), the line down to the next, the step's
/// name, its time and what it says.
fn step(last: bool, at: i64, name: &str, detail: String) -> gpui::Div {
    let c = match name {
        "filled" | "opened" => t::up_c(),
        "rejected" | "cancelled" | "canceled" | "closed" => t::down_c(),
        _ => t::acc_hi(),
    };
    let done = matches!(name, "filled" | "opened");
    div()
        .flex()
        .gap(px(10.))
        .child(
            div()
                .w(px(14.))
                .flex()
                .flex_col()
                .items_center()
                .pt(px(3.))
                .child(
                    div()
                        .size(px(9.))
                        .rounded_full()
                        .border_1()
                        .border_color(c)
                        .when(done, |d| d.bg(c)),
                )
                .when(!last, |d| d.child(div().w(px(1.)).flex_1().min_h(px(18.)).bg(t::c(0.25)))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .pb(px(6.))
                .child(div().flex().gap(px(8.)).child(cap(name.to_uppercase(), 9.0, c)).child(num(
                    format!("{} {}", t::day(at), t::hm(at)),
                    9.5,
                    t::faint(),
                )))
                .child(t::body(detail, 11.5, t::text_a(0.85))),
        )
}

pub fn position(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let sym = id_of(p);
    let h = p.h(cx);
    let w = &h.world;
    let broker = if w.demo { "demo broker" } else { "Alpaca paper" };
    let pos = w.positions.iter().find(|x| x.s == sym).cloned();
    let px_now = w.px(&sym);
    let orders: Vec<nt_data::Order> = w.orders.iter().filter(|o| o.s == sym).cloned().collect();
    let Some(ps) = pos else {
        let why = decisions(p, &sym, None, cx);
        return scroll(
            "position",
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(t::body(format!("No open position in {sym} now."), 12.0, t::faint()))
                .child(why),
        );
    };
    let short = ps.qty < 0;
    let sign = if short { -1.0 } else { 1.0 };
    let q = ps.qty.unsigned_abs() as f64;
    let last = if px_now > 0.0 { px_now } else { ps.avg };
    let stop = (ps.stop > 0.0).then_some(ps.stop);
    let target = (ps.target > 0.0).then_some(ps.target);
    let r_mult = stop.filter(|v| (ps.avg - v).abs() > 1e-9).map(|v| (last - ps.avg) / (ps.avg - v));
    // What happened: the opening and every order's path on the symbol, oldest first.
    let mut story: Vec<(i64, String, String)> = vec![(
        ps.opened,
        "opened".into(),
        format!(
            "{} {} {} at {}{}",
            if short { "sell short" } else { "buy" },
            q,
            sym,
            fmt_px(ps.avg),
            if ps.by.is_empty() { String::new() } else { format!(" · by {}", ps.by) }
        ),
    )];
    for o in &orders {
        for (at, name, detail) in &o.path {
            story.push((
                *at,
                name.clone(),
                format!(
                    "{} {} {} @ {}{}",
                    o.side.label().to_lowercase(),
                    o.qty,
                    o.kind.label().to_lowercase(),
                    if o.px > 0.0 { fmt_px(o.px) } else { "market".into() },
                    if detail.is_empty() { String::new() } else { format!(" · {detail}") }
                ),
            ));
        }
    }
    story.sort_by_key(|x| x.0);
    let n = story.len();
    let head = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(num(
            format!("{sym} · {} {q}", if short { "short" } else { "long" }),
            16.0,
            t::text(),
        ))
        .child(nt_kit::badge("PAPER", nt_kit::BadgeKind::Info))
        .child(cap(broker, 9.5, t::dim()))
        .child(div().flex_1())
        .children(r_mult.map(|r| num(format!("{r:+.2} R"), 13.0, t::updown(r))));
    let money_row = div()
        .flex()
        .gap(px(22.))
        .child(nt_kit::kv("COST", t::money(ps.avg * q, false), t::text()))
        .child(nt_kit::kv("VALUE", t::money(last * q, false), t::text()))
        .child(nt_kit::kv(
            "P&L",
            t::money((last - ps.avg) * q * sign, true),
            t::updown((last - ps.avg) * sign),
        ))
        .child(nt_kit::kv(
            "OPENED",
            format!("{} {}", t::day(ps.opened), t::hm(ps.opened)),
            t::text(),
        ))
        .child(nt_kit::kv("HELD", t::ago(ps.opened), t::dim()));
    let who = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(cap("OPENED BY", 9.0, t::dim()))
        .child(num(if ps.by.is_empty() { "—".into() } else { ps.by.clone() }, 11.0, t::agent()))
        .child(cap("PROGRAM", 9.0, t::dim()))
        .child(num(
            if ps.strategy.is_empty() { "—".into() } else { ps.strategy.clone() },
            11.0,
            t::acc_hi(),
        ))
        .when(stop.is_none(), |d| d.child(cap("NO STOP", 9.0, t::alert())));
    let story_el = div().flex().flex_col().child(cap("WHAT HAPPENED", 10.5, t::acc_hi())).children(
        story
            .into_iter()
            .enumerate()
            .map(|(i, (at, name, detail))| step(i + 1 == n, at, &name, detail)),
    );
    let why = decisions(p, &sym, None, cx);
    scroll(
        "position",
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(head)
            .child(scale(stop, ps.avg, last, target, q * sign))
            .child(money_row)
            .child(who)
            .child(story_el)
            .child(why),
    )
}

pub fn order(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let id = id_of(p);
    let h = p.h(cx);
    let Some(o) = h.world.orders.iter().find(|o| o.id == id).cloned() else {
        return div()
            .p(px(16.))
            .child(nt_kit::empty("The order is gone", "the paper account no longer lists it"))
            .into_any_element();
    };
    let last = h.world.px(&o.s);
    let buy = o.side == nt_data::Side::Buy;
    let working = o.status == OrderStatus::Working;
    let head = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(num(
            format!(
                "{} {} {} {} @ {}",
                o.kind.label(),
                o.side.label(),
                o.qty,
                o.s,
                if o.px > 0.0 { fmt_px(o.px) } else { "market".into() }
            ),
            15.0,
            t::text(),
        ))
        .child(cap(
            o.status.label(),
            10.0,
            if working {
                t::acc_hi()
            } else if o.status == OrderStatus::Filled {
                t::up_c()
            } else {
                t::dim()
            },
        ))
        .when(working, |d| d.child(cap(role_of(&h.world, &o).to_uppercase(), 9.5, t::acc())))
        .child(div().flex_1())
        .children((working && o.px > 0.0 && last > 0.0).then(|| {
            let d = o.px / last - 1.0;
            num(
                format!("{} from the price", t::pct(d, 2)),
                11.0,
                if d.abs() < 0.01 { t::alert() } else { t::dim() },
            )
        }));
    // The order's entry with its legs on one scale, as a position it would open.
    let real_leg = |v: Option<f64>| v.filter(|x| (x - o.px).abs() > 1e-9);
    let (loss, profit) = (real_leg(o.stop), real_leg(o.target));
    let legs = (o.px > 0.0 && last > 0.0 && (loss.is_some() || profit.is_some()))
        .then(|| scale(loss, o.px, last, profit, if buy { o.qty as f64 } else { -(o.qty as f64) }));
    let facts = div()
        .flex()
        .gap(px(22.))
        .child(nt_kit::kv("PLACED", format!("{} {}", t::day(o.placed), t::hm(o.placed)), t::text()))
        .child(nt_kit::kv("WORTH", t::money(o.px.max(last) * o.qty as f64, false), t::text()))
        .children(o.fill_px.map(|f| nt_kit::kv("FILLED AT", fmt_px(f), t::up_c())))
        .child(nt_kit::kv(
            "BY",
            if o.by.is_empty() { "—".into() } else { o.by.clone() },
            t::agent(),
        ));
    let n = o.path.len();
    let path = div()
        .flex()
        .flex_col()
        .child(cap("ITS PATH", 10.5, t::acc_hi()))
        .children(o.path.iter().enumerate().map(|(i, (at, name, detail))| {
            step(
                i + 1 == n,
                *at,
                name,
                if detail.is_empty() { o.note.clone() } else { detail.clone() },
            )
        }))
        .child(num(format!("Alpaca id {} · {}", o.id, o.note), 9.5, t::faint()));
    let why = decisions(p, &o.s, Some(o.placed), cx);
    scroll(
        "order",
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(head)
            .children(legs)
            .child(facts)
            .child(path)
            .child(why),
    )
}

pub fn agents_on(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let sym = id_of(p);
    let agents: Vec<crate::hub::AgentInfo> =
        p.h(cx).agents.iter().filter(|a| a.universe.contains(&sym)).cloned().collect();
    let list = div().flex().flex_col().gap(px(4.)).child(cap(format!("AGENTS WATCHING {sym} · {}", agents.len()), 10.5, t::acc_hi())).when(agents.is_empty(), |d| {
        d.child(t::body("No agent has this symbol in its universe; the journal below shows any that wrote about it.", 11.0, t::faint()))
    }).children(agents.into_iter().enumerate().map(|(i, a)| {
        let name = a.name.clone();
        div()
            .id(("agent-on", i))
            .flex()
            .items_center()
            .gap(px(8.))
            .py(px(3.))
            .cursor_pointer()
            .hover(|d| d.bg(t::c(0.05)))
            .child(div().size(px(7.)).rounded_full().bg(if a.active() { t::up_c() } else { t::faint() }))
            .child(num(a.name.clone(), 12.0, t::text()))
            .child(cap(a.kind.to_uppercase(), 9.0, t::dim()))
            .child(t::body(a.description.clone(), 10.5, t::text_a(0.6)))
            .on_click(move |_, w, cx| crate::shell::open_agent_tab(cx, &name, w))
    }));
    let why = decisions(p, &sym, None, cx);
    scroll("agents-on", div().flex().flex_col().gap(px(14.)).child(list).child(why))
}

/// What an order is for: the stop or the target of the position it closes, closing it,
/// adding to it, or opening one.
pub(crate) fn role_of(w: &nt_data::World, o: &nt_data::Order) -> String {
    let pos = w.positions.iter().find(|p| p.s == o.s);
    let closes = pos.is_some_and(|p| (p.qty > 0) == (o.side == nt_data::Side::Sell));
    match (pos, closes) {
        (Some(p), true) => {
            let what = format!("{} {}", if p.qty > 0 { "long" } else { "short" }, p.qty.abs());
            if p.stop > 0.0 && (o.px - p.stop).abs() < 0.011 {
                format!("stop of the {what}")
            } else if p.target > 0.0 && (o.px - p.target).abs() < 0.011 {
                format!("target of the {what}")
            } else {
                format!("closes the {what}")
            }
        }
        (Some(_), false) => "adds to the position".into(),
        (None, _) => {
            if o.side == nt_data::Side::Buy {
                "opens a long".into()
            } else {
                "opens a short".into()
            }
        }
    }
}
