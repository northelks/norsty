//! Layout: a [`Chart`] at a size becomes a [`Scene`] of draw ops and hit regions.

use serde::{Deserialize, Serialize};

use crate::spec::{Chart, Mark, Ohlc, Role, XKind, YFmt};

/// A colour by role with an alpha.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Paint {
    pub role: Role,
    pub alpha: f32,
}

impl Paint {
    pub const fn new(role: Role, alpha: f32) -> Self {
        Self { role, alpha }
    }
    pub const fn solid(role: Role) -> Self {
        Self { role, alpha: 1.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    Start,
    Middle,
    End,
}

/// One draw op in pixels from the scene's top-left; text `y` is the top of the text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Rect { x: f32, y: f32, w: f32, h: f32, fill: Paint },
    Path { pts: Vec<(f32, f32)>, stroke: Paint, width: f32, dashed: bool },
    Fill { pts: Vec<(f32, f32)>, fill: Paint },
    Circle { cx: f32, cy: f32, r: f32, stroke: Paint, width: f32 },
    Text { x: f32, y: f32, text: String, size: f32, paint: Paint, anchor: Anchor },
}

/// A panel's place and scale, for mouse handlers (value at y).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PanelGeo {
    pub y0: f32,
    pub y1: f32,
    pub lo: f64,
    pub hi: f64,
    pub log: bool,
}

impl PanelGeo {
    pub fn y(&self, v: f64) -> f32 {
        let (a, b, v) = if self.log {
            (self.lo.ln(), self.hi.ln(), v.max(1e-12).ln())
        } else {
            (self.lo, self.hi, v)
        };
        self.y1 - ((v - a) / (b - a).max(1e-12)) as f32 * (self.y1 - self.y0)
    }
    pub fn value(&self, y: f32) -> f64 {
        let k = f64::from((self.y1 - y) / (self.y1 - self.y0).max(1e-6));
        if self.log {
            (self.lo.ln() + k * (self.hi.ln() - self.lo.ln())).exp()
        } else {
            self.lo + k * (self.hi - self.lo)
        }
    }
}

/// The x band of one step (a bar or a column), for hover and clicks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub x0: f32,
    pub x1: f32,
    pub index: usize,
}

/// A laid-out chart.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    /// The plot's left and right edge (the y axis labels sit right of `plot.1`).
    pub plot: (f32, f32),
    pub steps: usize,
    pub panels: Vec<PanelGeo>,
    pub hits: Vec<Hit>,
    pub ops: Vec<Op>,
}

impl Scene {
    /// The step under x.
    pub fn index_at(&self, x: f32) -> Option<usize> {
        if self.steps == 0 || x < self.plot.0 || x > self.plot.1 {
            return None;
        }
        let k = (x - self.plot.0) / (self.plot.1 - self.plot.0).max(1e-6);
        Some(((k * self.steps as f32) as usize).min(self.steps - 1))
    }
    /// The centre x of step `i`.
    pub fn x(&self, i: usize) -> f32 {
        let pw = self.plot.1 - self.plot.0;
        self.plot.0 + (i as f32 + 0.5) * pw / self.steps.max(1) as f32
    }
}

const AXIS_W: f32 = 56.0;
const TIME_H: f32 = 16.0;
const TITLE_H: f32 = 18.0;
const GAP: f32 = 8.0;
const FONT: f32 = 9.5;

/// Lays a chart out at `width` × `height` pixels.
pub fn layout(c: &Chart, width: f32, height: f32) -> Scene {
    let steps = c.steps();
    let top = if c.title.is_some() { TITLE_H } else { 2.0 };
    let bottom = height - if c.times.is_empty() { 2.0 } else { TIME_H };
    let plot = (0.0, (width - AXIS_W).max(10.0));
    let mut s = Scene { width, height, plot, steps, ..Default::default() };
    if let Some(t) = &c.title {
        s.ops.push(Op::Text {
            x: 2.0,
            y: 2.0,
            text: t.clone(),
            size: 11.0,
            paint: Paint::solid(Role::Text),
            anchor: Anchor::Start,
        });
    }
    if steps == 0 || c.panels.is_empty() || bottom - top < 10.0 {
        return s;
    }
    let pw = plot.1 - plot.0;
    let step = pw / steps as f32;
    let xc = |i: usize| plot.0 + (i as f32 + 0.5) * step;
    s.hits = (0..steps)
        .map(|i| Hit { x0: plot.0 + i as f32 * step, x1: plot.0 + (i + 1) as f32 * step, index: i })
        .collect();

    let total_w: f32 = c.panels.iter().map(|p| p.weight.max(0.01)).sum();
    let avail = bottom - top - GAP * (c.panels.len() - 1) as f32;
    let mut y = top;
    for p in &c.panels {
        let h = avail * p.weight.max(0.01) / total_w;
        let (lo, hi, log) = range(p, steps);
        let g = PanelGeo { y0: y, y1: y + h, lo, hi, log };
        grid(&mut s.ops, &g, plot, p.y.fmt);
        if let Some(l) = &p.label {
            s.ops.push(Op::Text {
                x: plot.0 + 4.0,
                y: g.y0 + 2.0,
                text: l.clone(),
                size: FONT,
                paint: Paint::new(Role::Dim, 0.8),
                anchor: Anchor::Start,
            });
        }
        for m in &p.marks {
            mark(&mut s.ops, m, &g, plot, step, &xc);
        }
        s.panels.push(g);
        y += h + GAP;
    }
    if !c.times.is_empty() && c.x == XKind::Index {
        time_axis(&mut s.ops, &c.times, plot, bottom, step);
    }
    s
}

/// The y range of a panel over all its marks, padded; log only when everything is positive.
fn range(p: &crate::spec::Panel, steps: usize) -> (f64, f64, bool) {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut take = |v: f64| {
        if v.is_finite() {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    };
    for m in &p.marks {
        match m {
            Mark::Line { ys, .. } | Mark::Bars { ys } => ys.iter().copied().for_each(&mut take),
            Mark::Area { ys, base, .. } => {
                ys.iter().copied().for_each(&mut take);
                if let Some(b) = base {
                    take(*b);
                }
            }
            Mark::Candles { bars } => bars.iter().for_each(|b| {
                take(b.l);
                take(b.h);
            }),
            Mark::Columns { cols, box_size, log } => cols.iter().for_each(|c| {
                let half = if *log { c.lo * box_size / 2.0 } else { box_size / 2.0 };
                take(c.lo - half);
                take(c.hi + half);
            }),
            Mark::Markers { points } => points.iter().for_each(|m| take(m.y)),
            Mark::HLine { y, .. } => take(*y),
        }
        if let Mark::Bars { .. } = m {
            take(0.0);
        }
    }
    if p.zero {
        take(0.0);
    }
    let _ = steps;
    if !lo.is_finite() {
        return (0.0, 1.0, false);
    }
    if hi - lo < 1e-12 {
        let d = if lo.abs() > 1e-9 { lo.abs() * 0.01 } else { 1.0 };
        lo -= d;
        hi += d;
    }
    let log = p.y.log && lo > 0.0;
    if log {
        let (a, b) = (lo.ln(), hi.ln());
        let pad = (b - a) * 0.06;
        return ((a - pad).exp(), (b + pad).exp(), true);
    }
    let pad = (hi - lo) * 0.06;
    (lo - pad, hi + pad, false)
}

/// A step for grid lines: 1, 2, 2.5 or 5 times a power of ten, about 44 px apart.
pub fn nice_step(range: f64, px_h: f32) -> f64 {
    let raw = range / f64::from((px_h / 44.0).max(1.0));
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let mag = 10f64.powf(raw.log10().floor());
    for m in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if m * mag >= raw {
            return m * mag;
        }
    }
    10.0 * mag
}

/// A value as text in the panel's format.
pub fn fmt_value(v: f64, f: YFmt) -> String {
    match f {
        YFmt::Percent => format!("{:.0}%", v * 100.0),
        YFmt::Plain if v.abs() >= 1e6 => format!("{:.1}M", v / 1e6),
        YFmt::Plain if v.abs() >= 1e4 => format!("{:.0}k", v / 1e3),
        YFmt::Price | YFmt::Plain if v.abs() >= 1000.0 => format!("{v:.0}"),
        YFmt::Price | YFmt::Plain if v.abs() >= 1.0 => format!("{v:.2}"),
        YFmt::Price | YFmt::Plain => format!("{v:.3}"),
    }
}

fn grid(ops: &mut Vec<Op>, g: &PanelGeo, plot: (f32, f32), f: YFmt) {
    let st = nice_step(g.hi - g.lo, g.y1 - g.y0);
    let mut v = (g.lo / st).ceil() * st;
    let mut n = 0;
    while v <= g.hi && n < 40 {
        let y = g.y(v);
        ops.push(Op::Path {
            pts: vec![(plot.0, y), (plot.1, y)],
            stroke: Paint::new(Role::Grid, 1.0),
            width: 1.0,
            dashed: false,
        });
        ops.push(Op::Text {
            x: plot.1 + 6.0,
            y: y - 6.0,
            text: fmt_value(v, f),
            size: FONT,
            paint: Paint::new(Role::Dim, 0.8),
            anchor: Anchor::Start,
        });
        v += st;
        n += 1;
    }
}

/// Min and max per pixel column, so a long series draws in O(width) and keeps its spikes.
fn decimate(ys: &[f64], xc: &dyn Fn(usize) -> f32, step: f32) -> Vec<(usize, f64)> {
    if step >= 1.0 || ys.len() < 4 {
        return ys.iter().copied().enumerate().filter(|(_, v)| v.is_finite()).collect();
    }
    let mut out = Vec::new();
    let mut cur: Option<(i64, (usize, f64), (usize, f64))> = None;
    for (i, v) in ys.iter().copied().enumerate().filter(|(_, v)| v.is_finite()) {
        let px = xc(i).floor() as i64;
        match &mut cur {
            Some((p, mn, mx)) if *p == px => {
                if v < mn.1 {
                    *mn = (i, v);
                }
                if v > mx.1 {
                    *mx = (i, v);
                }
            }
            _ => {
                if let Some((_, mn, mx)) = cur.take() {
                    push_pair(&mut out, mn, mx);
                }
                cur = Some((px, (i, v), (i, v)));
            }
        }
    }
    if let Some((_, mn, mx)) = cur {
        push_pair(&mut out, mn, mx);
    }
    out
}

fn push_pair(out: &mut Vec<(usize, f64)>, a: (usize, f64), b: (usize, f64)) {
    if a.0 == b.0 {
        out.push(a);
    } else if a.0 < b.0 {
        out.extend([a, b]);
    } else {
        out.extend([b, a]);
    }
}

fn mark(
    ops: &mut Vec<Op>,
    m: &Mark,
    g: &PanelGeo,
    plot: (f32, f32),
    step: f32,
    xc: &dyn Fn(usize) -> f32,
) {
    match m {
        Mark::Line { ys, role, width, label } => {
            let pts: Vec<_> =
                decimate(ys, xc, step).into_iter().map(|(i, v)| (xc(i), g.y(v))).collect();
            if let (Some(l), Some(last)) = (label, pts.last()) {
                ops.push(Op::Text {
                    x: last.0 - 4.0,
                    y: last.1 - 14.0,
                    text: l.clone(),
                    size: FONT,
                    paint: Paint::new(*role, 0.9),
                    anchor: Anchor::End,
                });
            }
            if pts.len() > 1 {
                ops.push(Op::Path {
                    pts,
                    stroke: Paint::solid(*role),
                    width: width.unwrap_or(1.3),
                    dashed: false,
                });
            }
        }
        Mark::Area { ys, role, base, alpha } => {
            let mut pts: Vec<_> =
                decimate(ys, xc, step).into_iter().map(|(i, v)| (xc(i), g.y(v))).collect();
            if let (Some(a), Some(b)) = (pts.first().copied(), pts.last().copied()) {
                let by = base.map_or(g.y1, |v| g.y(v));
                pts.push((b.0, by));
                pts.push((a.0, by));
                ops.push(Op::Fill { pts, fill: Paint::new(*role, *alpha) });
            }
        }
        Mark::Candles { bars } => candles(ops, bars, g, plot, step),
        Mark::Columns { cols, box_size, log } => {
            let cw = step.min(14.0);
            for (i, c) in cols.iter().enumerate() {
                let x = xc(i);
                let mut v = c.lo;
                let mut n = 0;
                while v <= c.hi * (1.0 + 1e-9) && n < 400 {
                    let next = if *log { v * (1.0 + box_size) } else { v + box_size };
                    let (ya, yb) = (g.y(v - (next - v) / 2.0), g.y(v + (next - v) / 2.0));
                    let r = ((ya - yb).abs().min(cw) / 2.0 - 1.0).max(1.0);
                    let cy = (ya + yb) / 2.0;
                    if c.up {
                        let role = Paint::solid(Role::Up);
                        ops.push(Op::Path {
                            pts: vec![(x - r, cy - r), (x + r, cy + r)],
                            stroke: role,
                            width: 1.2,
                            dashed: false,
                        });
                        ops.push(Op::Path {
                            pts: vec![(x - r, cy + r), (x + r, cy - r)],
                            stroke: role,
                            width: 1.2,
                            dashed: false,
                        });
                    } else {
                        ops.push(Op::Circle {
                            cx: x,
                            cy,
                            r,
                            stroke: Paint::solid(Role::Down),
                            width: 1.2,
                        });
                    }
                    v = next;
                    n += 1;
                }
            }
        }
        Mark::Markers { points } => {
            for p in points {
                let (x, y) = (xc(p.i), g.y(p.y));
                let (d, role) = if p.up { (1.0, Role::Up) } else { (-1.0, Role::Down) };
                let tip = y + d * 3.0;
                let base = tip + d * 7.0;
                ops.push(Op::Fill {
                    pts: vec![(x, tip), (x - 4.5, base), (x + 4.5, base)],
                    fill: Paint::solid(role),
                });
                if let Some(l) = &p.label {
                    ops.push(Op::Text {
                        x,
                        y: if p.up { base + 1.0 } else { base - 11.0 },
                        text: l.clone(),
                        size: 8.5,
                        paint: Paint::new(role, 0.9),
                        anchor: Anchor::Middle,
                    });
                }
            }
        }
        Mark::HLine { y, role, dashed, label } => {
            let yy = g.y(*y);
            ops.push(Op::Path {
                pts: vec![(plot.0, yy), (plot.1, yy)],
                stroke: Paint::new(*role, 0.8),
                width: 1.0,
                dashed: *dashed,
            });
            if let Some(l) = label {
                ops.push(Op::Text {
                    x: plot.1 - 4.0,
                    y: yy - 12.0,
                    text: l.clone(),
                    size: FONT,
                    paint: Paint::solid(*role),
                    anchor: Anchor::End,
                });
            }
        }
        Mark::Bars { ys } => {
            let w = (step * 0.7).max(1.0);
            let y0 = g.y(0.0);
            for (i, v) in ys.iter().enumerate().filter(|(_, v)| v.is_finite()) {
                let y = g.y(*v);
                let role = if *v >= 0.0 { Role::Up } else { Role::Down };
                ops.push(Op::Rect {
                    x: xc(i) - w / 2.0,
                    y: y.min(y0),
                    w,
                    h: (y - y0).abs().max(1.0),
                    fill: Paint::new(role, 0.8),
                });
            }
        }
    }
}

/// Candles; when a bar is narrower than 2 px, bars are merged into one per group.
fn candles(ops: &mut Vec<Op>, bars: &[Ohlc], g: &PanelGeo, plot: (f32, f32), step: f32) {
    let k = if step >= 2.0 { 1 } else { (2.0 / step).ceil() as usize };
    let gw = step * k as f32;
    let body = (gw * 0.7).clamp(1.0, 18.0);
    for (gi, ch) in bars.chunks(k).enumerate() {
        let b = Ohlc {
            o: ch[0].o,
            c: ch[ch.len() - 1].c,
            h: ch.iter().map(|b| b.h).fold(f64::MIN, f64::max),
            l: ch.iter().map(|b| b.l).fold(f64::MAX, f64::min),
        };
        if !(b.o.is_finite() && b.c.is_finite()) {
            continue;
        }
        let x = plot.0 + (gi as f32 + 0.5) * gw;
        let role = if b.c >= b.o { Role::Up } else { Role::Down };
        ops.push(Op::Path {
            pts: vec![(x, g.y(b.h)), (x, g.y(b.l))],
            stroke: Paint::solid(role),
            width: 1.0,
            dashed: false,
        });
        let (ya, yb) = (g.y(b.o), g.y(b.c));
        ops.push(Op::Rect {
            x: x - body / 2.0,
            y: ya.min(yb),
            w: body,
            h: (ya - yb).abs().max(1.0),
            fill: Paint::solid(role),
        });
    }
}

/// Date labels about 90 px apart: years, months or days by the span.
fn time_axis(ops: &mut Vec<Op>, times: &[i64], plot: (f32, f32), y: f32, step: f32) {
    let (Some(a), Some(b)) = (times.first(), times.last()) else { return };
    let span_days = (b - a) / 86_400;
    let every = ((90.0 / step).ceil() as usize).max(1);
    let mut last = String::new();
    for (i, t) in times.iter().enumerate().step_by(every) {
        let (yy, mm, dd) = civil(*t);
        let text = if span_days > 3 * 365 {
            format!("{yy}")
        } else if span_days > 90 {
            format!("{} {:02}", MONTHS[(mm - 1) as usize], yy % 100)
        } else {
            format!("{} {dd}", MONTHS[(mm - 1) as usize])
        };
        if text == last {
            continue;
        }
        let x = plot.0 + (i as f32 + 0.5) * step;
        if x < plot.0 + 18.0 || x > plot.1 - 18.0 {
            continue;
        }
        ops.push(Op::Text {
            x,
            y: y + 3.0,
            text: text.clone(),
            size: FONT,
            paint: Paint::new(Role::Dim, 0.8),
            anchor: Anchor::Middle,
        });
        last = text;
    }
}

const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Epoch seconds to a UTC (year, month, day), by Howard Hinnant's civil-from-days.
pub fn civil(t: i64) -> (i64, u32, u32) {
    let z = t.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::Chart;

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(1_709_251_200), (2024, 3, 1));
    }

    #[test]
    fn long_lines_are_decimated() {
        let ys: Vec<f64> = (0..100_000).map(|i| f64::from(i % 97)).collect();
        let s = layout(&Chart::lines(vec![(ys, Role::Accent)], false), 400.0, 200.0);
        let n = s
            .ops
            .iter()
            .map(|o| if let Op::Path { pts, .. } = o { pts.len() } else { 0 })
            .max()
            .unwrap_or(0);
        assert!(n <= 2 * 400, "{n} points");
        assert_eq!(s.index_at(s.x(5_000)), Some(5_000));
    }
}
