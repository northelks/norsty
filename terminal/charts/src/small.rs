//! The other charts (`line_chart`, `bar_chart`, `radar_chart`, `calendar_heatmap`,
//! `color_wall` and the insight charts): equity with drawdown, bars, a radar, a calendar
//! heat map, the colour wall, a market map (treemap), a scatter (rotation graph), a
//! histogram and a donut. All take plain numbers.

use std::f32::consts::PI;

use gpui::{Hsla, prelude::*};
use nt_kit::hud::{Label, arc_pts, dashed, hline, origin, paint, poly, polygon, rect, vline};
use nt_kit::theme::{self as t, MONO};

use crate::nice_step;

/// A line chart of one or more series, with an optional zero line and axis.
pub fn lines(series: Vec<(Vec<f64>, Hsla)>, zero: bool, axis: bool) -> impl IntoElement {
    paint(move |b, w, cx| {
        let (x, y, wd, h) = origin(&b);
        let pw = if axis { wd - 54.0 } else { wd };
        let all = series.iter().flat_map(|s| s.0.iter().copied()).filter(|v| v.is_finite());
        let (mut lo, mut hi) =
            all.fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(v), a.1.max(v)));
        if zero {
            lo = lo.min(0.0);
            hi = hi.max(0.0);
        }
        if !lo.is_finite() || hi <= lo {
            return;
        }
        let pad = (hi - lo) * 0.06;
        let (lo, hi) = (lo - pad, hi + pad);
        let yv = |v: f64| y + h - ((v - lo) / (hi - lo)) as f32 * h;
        if axis {
            let st = nice_step(hi - lo, h);
            let mut p = (lo / st).ceil() * st;
            while p <= hi {
                hline(w, x, x + pw, yv(p), 1.0, t::c(0.05));
                Label::new(w, format!("{p:.2}"), 9.5, t::text_a(0.6), MONO).paint(
                    w,
                    cx,
                    x + pw + 6.0,
                    yv(p) - 6.0,
                );
                p += st;
            }
        }
        if zero {
            dashed(w, (x, yv(0.0)), (x + pw, yv(0.0)), 1.0, t::c(0.3));
        }
        for (v, c) in &series {
            let n = v.len().max(2) - 1;
            let pts: Vec<(f32, f32)> = v
                .iter()
                .enumerate()
                .filter(|(_, p)| p.is_finite())
                .map(|(i, p)| (x + i as f32 / n as f32 * pw, yv(*p)))
                .collect();
            poly(w, &pts, 1.3, *c);
        }
    })
    .size_full()
}

/// Equity (top) and drawdown (bottom) from an equity series, through the chart core (K13).
pub fn equity(eq: Vec<f64>, bench: Option<Vec<f64>>) -> impl IntoElement {
    let spec = norsty_charts::Chart::equity(&eq, bench.as_deref(), Vec::new());
    crate::scene::chart(std::rc::Rc::new(spec), None)
}

/// One closed or open trade of a run: its first and last bar and what it made.
#[derive(Debug, Clone, Copy)]
pub struct TradeSpan {
    pub from: usize,
    pub to: usize,
    pub ret: f64,
    pub open: bool,
}

/// A run's profit as it grew: the return from the start as an area (green above zero, red
/// below) over the bands of its trades (each coloured by what it made, labelled when wide
/// enough), buy and hold as a thin line, and the drawdown hanging below. The x axis holds
/// `total` bars, so a run read as of an earlier bar grows from the left.
pub fn profit(
    equity: Vec<f64>,
    bench: Vec<f64>,
    drawdown: Vec<f64>,
    trades: Vec<TradeSpan>,
    total: usize,
) -> impl IntoElement {
    paint(move |b, w, cx| {
        let (x, y, wd, h) = origin(&b);
        let Some(&first) = equity.iter().find(|v| v.is_finite() && **v > 0.0) else { return };
        let pw = wd - 60.0;
        let n = total.max(2) - 1;
        let xv = |i: usize| x + i as f32 / n as f32 * pw;
        let ret = |v: f64| v / first - 1.0;
        let bench_first = bench.iter().copied().find(|v| v.is_finite() && *v > 0.0);
        let rets: Vec<f64> = equity.iter().map(|v| ret(*v)).collect();
        let bench_rets: Vec<f64> = match bench_first {
            Some(b0) => bench.iter().map(|v| v / b0 - 1.0).collect(),
            None => Vec::new(),
        };
        // Top: the return; bottom: the drawdown strip.
        let dd_h = (h * 0.24).clamp(36.0, 120.0);
        let top_h = h - dd_h - 8.0;
        // The strategy sets the scale: a small position next to buy and hold would be a flat
        // line on the benchmark's scale. Buy and hold is drawn on its own, as a shape.
        let (mut lo, mut hi) = rets
            .iter()
            .filter(|v| v.is_finite())
            .fold((0.0f64, 0.0f64), |a, v| (a.0.min(*v), a.1.max(*v)));
        let pad = ((hi - lo) * 0.08).max(0.005);
        lo -= pad;
        hi += pad;
        let yv = |v: f64| y + top_h - ((v - lo) / (hi - lo)) as f32 * top_h;
        let zero = yv(0.0);

        // The trades first, as bands behind everything.
        for tr in &trades {
            let (x0, x1) = (xv(tr.from), xv(tr.to.max(tr.from)));
            let colour = if tr.ret >= 0.0 { t::up_c() } else { t::down_c() };
            let a = if tr.open { 0.06 } else { 0.11 };
            rect(w, x0, y, (x1 - x0).max(2.0), top_h, t::alpha(colour, a));
            vline(w, x0, y, y + top_h, 1.0, t::alpha(colour, 0.35));
            if x1 - x0 > 46.0 {
                let text = format!("{:+.1}%", tr.ret * 100.0);
                let l = Label::new(w, text, 10.0, t::alpha(colour, 0.95), MONO);
                l.paint(w, cx, (x0 + x1) / 2.0 - l.width() / 2.0, y + 4.0);
            }
        }

        // The grid and its labels on the right.
        let step = nice_step(hi - lo, top_h);
        let mut p = (lo / step).ceil() * step;
        while p <= hi {
            hline(w, x, x + pw, yv(p), 1.0, t::c(0.05));
            Label::new(w, format!("{:+.0}%", p * 100.0), 9.5, t::text_a(0.55), MONO).paint(
                w,
                cx,
                x + pw + 8.0,
                yv(p) - 6.0,
            );
            p += step;
        }

        // The return as an area: what is above zero green, below red.
        let pts: Vec<(f32, f32)> = rets
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_finite())
            .map(|(i, v)| (xv(i), yv(*v)))
            .collect();
        if let (Some(a), Some(z)) = (pts.first(), pts.last()) {
            let mut above: Vec<(f32, f32)> = vec![(a.0, zero)];
            above.extend(pts.iter().map(|&(px, py)| (px, py.min(zero))));
            above.push((z.0, zero));
            polygon(w, &above, t::alpha(t::up_c(), 0.35));
            let mut below: Vec<(f32, f32)> = vec![(a.0, zero)];
            below.extend(pts.iter().map(|&(px, py)| (px, py.max(zero))));
            below.push((z.0, zero));
            polygon(w, &below, t::alpha(t::down_c(), 0.35));
        }
        hline(w, x, x + pw, zero, 1.0, t::c(0.3));
        let (b_lo, b_hi) = bench_rets
            .iter()
            .filter(|v| v.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| (a.0.min(*v), a.1.max(*v)));
        let b_span = (b_hi - b_lo).max(1e-9);
        let bench_pts: Vec<(f32, f32)> = bench_rets
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_finite())
            .map(|(i, v)| (xv(i), y + top_h * 0.92 - ((v - b_lo) / b_span) as f32 * top_h * 0.84))
            .collect();
        poly(w, &bench_pts, 1.0, t::c(0.28));
        poly(w, &pts, 2.0, t::text_a(0.95));
        if let Some(&(px_end, py_end)) = pts.last() {
            let now = rets.iter().rev().find(|v| v.is_finite()).copied().unwrap_or(0.0);
            let colour = if now >= 0.0 { t::up_c() } else { t::down_c() };
            rect(w, px_end - 3.0, py_end - 3.0, 6.0, 6.0, colour);
            let l = Label::new(w, format!("{:+.1}%", now * 100.0), 11.0, colour, MONO);
            rect(w, x + pw + 4.0, py_end - 8.0, l.width() + 8.0, 16.0, t::bg1());
            l.paint(w, cx, x + pw + 8.0, py_end - 7.0);
        }
        if let Some(last) = bench_rets.last().filter(|_| !bench_pts.is_empty()) {
            let text = format!("buy and hold {:+.0}%, own scale", last * 100.0);
            Label::new(w, text, 9.0, t::c(0.5), MONO).paint(w, cx, x + 6.0, y + top_h - 16.0);
        }

        // The drawdown, hanging from its own zero.
        let dy = y + top_h + 8.0;
        let worst = drawdown.iter().copied().filter(|v| v.is_finite()).fold(0.0f64, f64::min);
        let depth = worst.abs().max(0.01);
        let dd_pts: Vec<(f32, f32)> = drawdown
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_finite())
            .map(|(i, v)| (xv(i), dy + (v.abs() / depth) as f32 * (dd_h - 4.0)))
            .collect();
        rect(w, x, dy, pw, dd_h, t::c(0.025));
        if let (Some(a), Some(z)) = (dd_pts.first(), dd_pts.last()) {
            let mut area = vec![(a.0, dy)];
            area.extend(dd_pts.iter().copied());
            area.push((z.0, dy));
            polygon(w, &area, t::alpha(t::down_c(), 0.45));
            poly(w, &dd_pts, 1.0, t::alpha(t::down_c(), 0.9));
        }
        Label::new(w, "drawdown", 9.0, t::faint(), MONO).paint(w, cx, x + 4.0, dy + 2.0);
        Label::new(w, format!("{:.1}%", worst * 100.0), 9.5, t::alpha(t::down_c(), 0.9), MONO)
            .paint(w, cx, x + pw + 8.0, dy + dd_h - 14.0);
    })
    .size_full()
}

/// Bars: values with labels, vertical; colour by sign.
pub fn bars(v: Vec<(String, f64)>, horizontal: bool) -> impl IntoElement {
    paint(move |b, w, cx| {
        let (x, y, wd, h) = origin(&b);
        if v.is_empty() {
            return;
        }
        let m = v.iter().map(|p| p.1.abs()).fold(0.0, f64::max).max(1e-9);
        let any_neg = v.iter().any(|p| p.1 < 0.0);
        if horizontal {
            let rh = h / v.len() as f32;
            let lw = 70.0;
            let zx = if any_neg { x + lw + (wd - lw) / 2.0 } else { x + lw };
            let span = if any_neg { (wd - lw) / 2.0 - 40.0 } else { wd - lw - 50.0 };
            for (i, (l, val)) in v.iter().enumerate() {
                let yy = y + i as f32 * rh;
                Label::new(w, l.clone(), 9.5, t::text_a(0.75), MONO).paint(
                    w,
                    cx,
                    x,
                    yy + rh / 2.0 - 6.0,
                );
                let len = (val.abs() / m) as f32 * span;
                let c = if *val >= 0.0 { t::up_c() } else { t::down_c() };
                let x0 = if *val >= 0.0 { zx } else { zx - len };
                rect(w, x0, yy + rh * 0.2, len.max(1.0), rh * 0.6, t::alpha(c, 0.7));
                Label::new(w, format!("{val:.2}"), 9.0, t::text_a(0.6), MONO).paint(
                    w,
                    cx,
                    if *val >= 0.0 { zx + len + 4.0 } else { x0 - 36.0 },
                    yy + rh / 2.0 - 6.0,
                );
            }
        } else {
            let bw = wd / v.len() as f32;
            let base = if any_neg { y + h / 2.0 } else { y + h - 14.0 };
            let span = if any_neg { h / 2.0 - 16.0 } else { h - 28.0 };
            for (i, (l, val)) in v.iter().enumerate() {
                let xx = x + i as f32 * bw;
                let len = (val.abs() / m) as f32 * span;
                let c = if *val >= 0.0 { t::up_c() } else { t::down_c() };
                let y0 = if *val >= 0.0 { base - len } else { base };
                rect(w, xx + bw * 0.18, y0, bw * 0.64, len.max(1.0), t::alpha(c, 0.7));
                let lb = Label::new(w, l.clone(), 9.0, t::text_a(0.6), MONO);
                lb.paint(w, cx, xx + bw / 2.0 - lb.width() / 2.0, y + h - 12.0);
            }
            hline(w, x, x + wd, base, 1.0, t::c(0.25));
        }
    })
    .size_full()
}

/// A radar of 0..1 values.
pub fn radar(v: Vec<(String, f64)>) -> impl IntoElement {
    paint(move |b, w, cx| {
        let (x, y, wd, h) = origin(&b);
        let o = (x + wd / 2.0, y + h / 2.0);
        let r = wd.min(h) / 2.0 - 26.0;
        let n = v.len().max(3);
        for ring in 1..=4 {
            let rr = r * ring as f32 / 4.0;
            let pts: Vec<_> = (0..=n)
                .map(|i| {
                    let a = -PI / 2.0 + i as f32 * 2.0 * PI / n as f32;
                    (o.0 + a.cos() * rr, o.1 + a.sin() * rr)
                })
                .collect();
            poly(w, &pts, 1.0, t::c(0.12));
        }
        let mut pts = Vec::new();
        for (i, (l, val)) in v.iter().enumerate() {
            let a = -PI / 2.0 + i as f32 * 2.0 * PI / n as f32;
            poly(w, &[o, (o.0 + a.cos() * r, o.1 + a.sin() * r)], 1.0, t::c(0.12));
            let rr = r * val.clamp(0.0, 1.0) as f32;
            pts.push((o.0 + a.cos() * rr, o.1 + a.sin() * rr));
            let lb = Label::new(w, l.clone(), 9.0, t::text_a(0.7), MONO);
            lb.paint(
                w,
                cx,
                o.0 + a.cos() * (r + 14.0) - lb.width() / 2.0,
                o.1 + a.sin() * (r + 12.0) - 6.0,
            );
        }
        if pts.len() >= 3 {
            polygon(w, &pts, t::c(0.18));
            let mut closed = pts.clone();
            closed.push(pts[0]);
            poly(w, &closed, 1.4, t::acc_hi());
        }
    })
    .size_full()
}

/// A calendar heat map: one cell per day (week columns × weekday rows), colour by value.
pub fn calendar(days: Vec<(i64, f64)>) -> impl IntoElement {
    paint(move |b, w, cx| {
        let (x, y, wd, h) = origin(&b);
        if days.is_empty() {
            return;
        }
        let d0 = days[0].0 - i64::from(nt_data::cal::weekday(days[0].0));
        let weeks = ((days.last().map_or(d0, |d| d.0) - d0) / 7 + 1) as f32;
        let cell = ((wd - 30.0) / weeks).min((h - 14.0) / 5.0).max(2.0);
        let m = days.iter().map(|d| d.1.abs()).fold(0.0, f64::max).max(1e-9);
        for (i, wdn) in ["M", "T", "W", "T", "F"].iter().enumerate() {
            Label::new(w, *wdn, 8.0, t::faint(), MONO).paint(w, cx, x, y + 14.0 + i as f32 * cell);
        }
        let mut last_m = 0;
        for (d, v) in &days {
            let wk = ((d - d0) / 7) as f32;
            let wdn = nt_data::cal::weekday(*d);
            if wdn > 4 {
                continue;
            }
            let c = if *v >= 0.0 { t::up_c() } else { t::down_c() };
            let a = 0.12 + 0.8 * (v.abs() / m) as f32;
            rect(
                w,
                x + 14.0 + wk * cell,
                y + 14.0 + wdn as f32 * cell,
                cell - 1.0,
                cell - 1.0,
                t::alpha(c, a),
            );
            let (_, mo, _) = nt_data::cal::civil(*d);
            if mo != last_m {
                Label::new(w, nt_data::cal::MONTHS[mo as usize - 1], 8.0, t::faint(), MONO).paint(
                    w,
                    cx,
                    x + 14.0 + wk * cell,
                    y,
                );
                last_m = mo;
            }
        }
    })
    .size_full()
}

/// The colour wall: rows (symbols) × columns (days), each cell the day's return.
pub fn wall(rows: Vec<(String, Vec<f64>)>, label_w: f32) -> impl IntoElement {
    paint(move |b, w, cx| {
        let (x, y, wd, h) = origin(&b);
        if rows.is_empty() {
            return;
        }
        let n = rows.iter().map(|r| r.1.len()).max().unwrap_or(1).max(1);
        let rh = h / rows.len() as f32;
        let cw = (wd - label_w) / n as f32;
        for (i, (s, v)) in rows.iter().enumerate() {
            let yy = y + i as f32 * rh;
            if label_w > 0.0 && rh >= 8.0 {
                Label::new(w, s.clone(), (rh * 0.7).min(10.0), t::text_a(0.7), MONO)
                    .paint(w, cx, x, yy);
            }
            for (j, r) in v.iter().enumerate() {
                let k = (r.abs() / 0.03).min(1.0) as f32;
                let c = if *r >= 0.0 {
                    t::mix(t::c(0.15), t::up_c(), k)
                } else {
                    t::mix(t::c(0.15), t::down_c(), k)
                };
                rect(
                    w,
                    x + label_w + j as f32 * cw,
                    yy,
                    (cw - 0.6).max(0.5),
                    (rh - 0.6).max(0.5),
                    t::alpha(c, 0.35 + 0.6 * k),
                );
            }
        }
    })
    .size_full()
}

/// A histogram of values in `bins` bins, with a marker at `mark`.
pub fn histogram(v: Vec<f64>, bins: usize, mark: Option<f64>) -> impl IntoElement {
    paint(move |b, w, cx| {
        let (x, y, wd, h) = origin(&b);
        if v.is_empty() {
            return;
        }
        let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max).max(lo + 1e-9);
        let mut c = vec![0usize; bins];
        for x in &v {
            let i = (((x - lo) / (hi - lo)) * (bins - 1) as f64).round() as usize;
            c[i.min(bins - 1)] += 1;
        }
        let m = *c.iter().max().unwrap_or(&1) as f32;
        let bw = wd / bins as f32;
        for (i, n) in c.iter().enumerate() {
            let bh = *n as f32 / m * (h - 14.0);
            let mid = lo + (i as f64 + 0.5) / bins as f64 * (hi - lo);
            rect(
                w,
                x + i as f32 * bw + 0.5,
                y + h - 14.0 - bh,
                bw - 1.0,
                bh,
                t::alpha(if mid >= 0.0 { t::up_c() } else { t::down_c() }, 0.55),
            );
        }
        if let Some(mk) = mark {
            let xx = x + ((mk - lo) / (hi - lo)) as f32 * wd;
            vline(w, xx, y, y + h - 14.0, 1.5, t::acc_hi());
        }
        Label::new(w, format!("{lo:.2}"), 9.0, t::faint(), MONO).paint(w, cx, x, y + h - 12.0);
        let l = Label::new(w, format!("{hi:.2}"), 9.0, t::faint(), MONO);
        l.paint(w, cx, x + wd - l.width(), y + h - 12.0);
    })
    .size_full()
}

/// A donut of shares.
pub fn donut(v: Vec<(String, f64)>) -> impl IntoElement {
    paint(move |b, w, cx| {
        let (x, y, wd, h) = origin(&b);
        let o = (x + h / 2.0, y + h / 2.0);
        let r = h / 2.0 - 8.0;
        let total: f64 = v.iter().map(|p| p.1).sum::<f64>().max(1e-9);
        let mut a = -PI / 2.0;
        for (i, (l, val)) in v.iter().enumerate() {
            let sweep = (val / total) as f32 * 2.0 * PI;
            let c = t::alpha(t::acc(), 0.95 - i as f32 * 0.13);
            poly(w, &arc_pts(o, r, a, sweep - 0.03), 9.0, c);
            a += sweep;
            Label::new(w, format!("{l} {:.0}%", val / total * 100.0), 9.5, t::text_a(0.8), MONO)
                .paint(w, cx, x + h + 8.0, y + 4.0 + i as f32 * 15.0);
            rect(w, x + h, y + 8.0 + i as f32 * 15.0, 5.0, 5.0, c);
        }
        let _ = wd;
    })
    .size_full()
}
