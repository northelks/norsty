//! Diagnostics (plan 11.15, X2): how long the window's frames and the views' builds take,
//! recorded on the main thread and read by the Diagnostics place. A ring of the last 120
//! of each, and the spans of the slowest recent frame as a flame; nothing is written
//! anywhere.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

const KEEP: usize = 120;

/// One span of a frame's flame: what ran, how deep, when it started after the frame's
/// first span and how long it took, in ms.
#[derive(Clone, Debug)]
pub struct FlameRow {
    pub name: &'static str,
    pub depth: usize,
    pub start: f32,
    pub ms: f32,
}

/// The spans of one frame.
#[derive(Clone, Debug, Default)]
pub struct Flame {
    pub rows: Vec<FlameRow>,
    /// From the first span's start to the last span's end.
    pub ms: f32,
}

/// How long the slowest frame is kept before a newer one replaces it.
const FLAME_KEEP_S: f32 = 5.0;

#[derive(Default)]
struct Rings {
    last_frame: Option<Instant>,
    frames: VecDeque<f32>,
    views: BTreeMap<&'static str, VecDeque<f32>>,
    /// The spans open now, as their depth.
    open: usize,
    /// This frame's first span and its rows so far.
    frame_start: Option<Instant>,
    current: Vec<FlameRow>,
    /// The slowest recent frame and when it was taken.
    slowest: Option<(Instant, Flame)>,
}

thread_local! {
    static RINGS: RefCell<Rings> = RefCell::new(Rings::default());
}

fn push(q: &mut VecDeque<f32>, x: f32) {
    if q.len() == KEEP {
        q.pop_front();
    }
    q.push_back(x);
}

/// Called once a frame (the shell's render): the time since the last one, in ms. Gaps over
/// a second are idle, not slow frames, and are left out.
pub fn frame() {
    RINGS.with(|r| {
        let mut r = r.borrow_mut();
        let now = Instant::now();
        // The spans of the frame that just ended become a flame; the slowest of the last
        // few seconds is kept.
        let rows = std::mem::take(&mut r.current);
        r.frame_start = None;
        if !rows.is_empty() {
            let ms = rows.iter().map(|x| x.start + x.ms).fold(0.0, f32::max);
            let stale = r
                .slowest
                .as_ref()
                .is_none_or(|(at, f)| at.elapsed().as_secs_f32() > FLAME_KEEP_S || f.ms <= ms);
            if stale {
                r.slowest = Some((now, Flame { rows, ms }));
            }
        }
        if let Some(prev) = r.last_frame.replace(now) {
            let ms = now.duration_since(prev).as_secs_f32() * 1000.0;
            if ms < 1000.0 {
                push(&mut r.frames, ms);
            }
        }
    });
}

/// Times a view's build: `let _t = diag::span("market");` at the top of its render.
pub fn span(name: &'static str) -> Span {
    let at = Instant::now();
    let depth = RINGS.with(|r| {
        let mut r = r.borrow_mut();
        r.frame_start.get_or_insert(at);
        r.open += 1;
        r.open - 1
    });
    Span { name, at, depth }
}

pub struct Span {
    name: &'static str,
    at: Instant,
    depth: usize,
}

impl Drop for Span {
    fn drop(&mut self) {
        let ms = self.at.elapsed().as_secs_f32() * 1000.0;
        RINGS.with(|r| {
            let mut r = r.borrow_mut();
            r.open = r.open.saturating_sub(1);
            let start = r
                .frame_start
                .map_or(0.0, |f| self.at.saturating_duration_since(f).as_secs_f32() * 1000.0);
            r.current.push(FlameRow { name: self.name, depth: self.depth, start, ms });
            push(r.views.entry(self.name).or_default(), ms);
        });
    }
}

/// The slowest frame of the last few seconds, its spans by start.
pub fn flame() -> Flame {
    RINGS.with(|r| {
        let mut f = r.borrow().slowest.as_ref().map(|(_, f)| f.clone()).unwrap_or_default();
        f.rows.sort_by(|a, b| a.start.total_cmp(&b.start));
        f
    })
}

/// The last frame intervals, oldest first.
pub fn frames() -> Vec<f32> {
    RINGS.with(|r| r.borrow().frames.iter().copied().collect())
}

/// Each view's mean and worst build time over its ring, slowest mean first.
pub fn views() -> Vec<(&'static str, f32, f32)> {
    let mut out: Vec<(&'static str, f32, f32)> = RINGS.with(|r| {
        r.borrow()
            .views
            .iter()
            .map(|(k, q)| {
                (
                    *k,
                    q.iter().sum::<f32>() / q.len().max(1) as f32,
                    q.iter().copied().fold(0.0, f32::max),
                )
            })
            .collect()
    });
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}
