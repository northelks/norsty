//! NorstyLab's motion (plan 3.1): instruments switch on, they do not jump. Calm
//! durations (120-240 ms), one ease-out curve, no springs; nothing moves without a reason
//! and frames stop when nothing moves. The global [`Motion`] setting (full, calm, off)
//! scales or drops every animation; calm keeps only opacity.

use std::time::{Duration, Instant};

use gpui::{App, Global};

/// The motion setting (Settings → General).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Motion {
    #[default]
    Full,
    /// Only opacity transitions (macOS Reduce Motion turns this on).
    Calm,
    Off,
}

impl Motion {
    pub const ALL: [Motion; 3] = [Motion::Full, Motion::Calm, Motion::Off];
    pub fn label(self) -> &'static str {
        match self {
            Motion::Full => "Full",
            Motion::Calm => "Calm",
            Motion::Off => "Off",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "calm" | "Calm" => Motion::Calm,
            "off" | "Off" => Motion::Off,
            _ => Motion::Full,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Motion::Full => "full",
            Motion::Calm => "calm",
            Motion::Off => "off",
        }
    }
}

struct MotionGlobal(Motion);
impl Global for MotionGlobal {}

pub fn set(cx: &mut App, m: Motion) {
    cx.set_global(MotionGlobal(m));
}

pub fn get(cx: &App) -> Motion {
    cx.try_global::<MotionGlobal>().map_or(Motion::Full, |g| g.0)
}

/// Whether movement (not just opacity) is allowed.
pub fn moves(cx: &App) -> bool {
    get(cx) == Motion::Full
}

/// Whether anything animates at all.
pub fn animates(cx: &App) -> bool {
    get(cx) != Motion::Off
}

pub const FAST: Duration = Duration::from_millis(120);
pub const BASE: Duration = Duration::from_millis(180);
pub const SLOW: Duration = Duration::from_millis(240);
pub const LONG: Duration = Duration::from_millis(600);

/// A duration under the setting: zero when off.
pub fn dur(cx: &App, d: Duration) -> Duration {
    if animates(cx) { d } else { Duration::from_millis(1) }
}

/// cubic-bezier(0.2, 0.8, 0.2, 1): the one ease-out of the HUD.
pub fn ease(t: f32) -> f32 {
    bezier(0.2, 0.8, 0.2, 1.0, t.clamp(0.0, 1.0))
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0 }
}

/// A cubic Bézier timing function solved for x by Newton steps.
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let sx = |t: f32| ((ax * t + bx) * t + cx) * t;
    let dx = |t: f32| (3.0 * ax * t + 2.0 * bx) * t + cx;
    let mut t = x;
    for _ in 0..8 {
        let e = sx(t) - x;
        let d = dx(t);
        if e.abs() < 1e-5 || d.abs() < 1e-6 {
            break;
        }
        t -= e / d;
    }
    let t = t.clamp(0.0, 1.0);
    ((ay * t + by) * t + cy) * t
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn lerp64(a: f64, b: f64, t: f32) -> f64 {
    a + (b - a) * f64::from(t)
}

/// A value that moves to its target over a duration. Views keep one per animated figure
/// and ask [`Tween::value`] each frame; [`Tween::running`] says whether to ask for another
/// frame.
#[derive(Debug, Clone, Copy)]
pub struct Tween {
    from: f64,
    to: f64,
    start: Instant,
    dur: Duration,
}

impl Tween {
    pub fn new(v: f64) -> Self {
        Self { from: v, to: v, start: Instant::now(), dur: Duration::ZERO }
    }
    pub fn target(&self) -> f64 {
        self.to
    }
    /// Head for `v` from wherever the value is now.
    pub fn set(&mut self, v: f64, dur: Duration) {
        if (v - self.to).abs() < f64::EPSILON {
            return;
        }
        self.from = self.value();
        self.to = v;
        self.start = Instant::now();
        self.dur = dur;
    }
    pub fn jump(&mut self, v: f64) {
        self.from = v;
        self.to = v;
        self.dur = Duration::ZERO;
    }
    pub fn progress(&self) -> f32 {
        if self.dur.is_zero() {
            return 1.0;
        }
        (self.start.elapsed().as_secs_f32() / self.dur.as_secs_f32()).clamp(0.0, 1.0)
    }
    pub fn value(&self) -> f64 {
        lerp64(self.from, self.to, ease(self.progress()))
    }
    pub fn running(&self) -> bool {
        self.progress() < 1.0
    }
}

/// A one-shot pulse (a flash, a ripple): 1 at the start, 0 at the end.
#[derive(Debug, Clone, Copy)]
pub struct Pulse {
    start: Option<Instant>,
    dur: Duration,
}

impl Default for Pulse {
    fn default() -> Self {
        Self { start: None, dur: LONG }
    }
}

impl Pulse {
    pub fn fire(&mut self, dur: Duration) {
        self.start = Some(Instant::now());
        self.dur = dur;
    }
    /// 0..1 progress, `None` when idle.
    pub fn t(&self) -> Option<f32> {
        let s = self.start?;
        let t = s.elapsed().as_secs_f32() / self.dur.as_secs_f32().max(0.001);
        (t < 1.0).then_some(t)
    }
    /// Strength fading from 1 to 0.
    pub fn level(&self) -> f32 {
        self.t().map_or(0.0, |t| 1.0 - ease(t))
    }
    pub fn running(&self) -> bool {
        self.t().is_some()
    }
}
