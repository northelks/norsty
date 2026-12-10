//! The view over a chart (a port of `viewport.dart`): a horizontal window over bars or
//! columns in item units, with drag and rubber-band edges, inertia after a fling, zoom
//! around the item under the pointer and eased jumps; and a range that eases towards its
//! target, for the auto-fitted price axis. The view owns them and ticks them every frame
//! while they move (`tick` says whether another frame is wanted).

/// A window from `start` over `span` items of `count`.
#[derive(Debug, Clone)]
pub struct Viewport {
    pub start: f64,
    pub span: f64,
    pub min_span: f64,
    pub max_span: f64,
    /// Empty items kept after the last one, so the latest bar is not glued to the axis.
    pub right_pad: f64,
    /// Extra empty room allowed before the first item and after the last.
    pub left_room: f64,
    pub right_room: f64,
    count: usize,
    dragging: bool,
    /// Items per second.
    velocity: f64,
    anim: Option<Anim>,
}

#[derive(Debug, Clone, Copy)]
struct Anim {
    from: (f64, f64),
    to: (f64, f64),
    t: f64,
    dur: f64,
}

impl Default for Viewport {
    fn default() -> Self {
        Self::new(120.0, 10.0, 6000.0, 4.0)
    }
}

impl Viewport {
    pub fn new(span: f64, min_span: f64, max_span: f64, right_pad: f64) -> Self {
        Self {
            start: 0.0,
            span,
            min_span,
            max_span,
            right_pad,
            left_room: 0.0,
            right_room: 0.0,
            count: 0,
            dragging: false,
            velocity: 0.0,
            anim: None,
        }
    }

    pub fn count(&self) -> usize {
        self.count
    }
    pub fn end(&self) -> f64 {
        self.start + self.span
    }
    fn hi(&self) -> f64 {
        self.count as f64 + self.right_pad + self.right_room - self.span
    }
    fn lo(&self) -> f64 {
        0f64.min(self.hi()) - self.left_room
    }
    pub fn is_at_end(&self) -> bool {
        (self.start - self.hi()).abs() < 0.5
    }
    pub fn dragging(&self) -> bool {
        self.dragging
    }

    fn clamp_span(&self, s: f64) -> f64 {
        s.clamp(self.min_span, self.max_span.max(self.min_span))
    }

    /// Sets the number of items; a view at the end (or `to_end`) stays pinned to it.
    pub fn set_count(&mut self, count: usize, to_end: bool) {
        let pinned = to_end || self.count == 0 || self.is_at_end();
        self.count = count;
        self.span = self.clamp_span(self.span);
        if pinned {
            self.stop();
            self.start = self.hi();
        }
    }

    fn stop(&mut self) {
        self.velocity = 0.0;
        self.anim = None;
    }

    pub fn drag_start(&mut self) {
        self.dragging = true;
        self.stop();
    }

    /// Moves the content by `items` (positive moves it right, back in time); past an edge
    /// it gives way at 40 %.
    pub fn drag_by(&mut self, items: f64) {
        let out = self.start < self.lo() || self.start > self.hi();
        self.start -= if out { items * 0.4 } else { items };
    }

    pub fn drag_end(&mut self, items_per_sec: f64) {
        self.dragging = false;
        self.velocity = -items_per_sec;
    }

    /// Scales the span by `factor`, the item under `anchor` (0..1 across) staying put.
    pub fn zoom_at(&mut self, factor: f64, anchor: f64) {
        self.anim = None;
        let at = self.start + self.span * anchor;
        let next = self.clamp_span(self.span * factor);
        self.start = at - next * anchor;
        self.span = next;
        if !self.dragging {
            let (lo, hi) = (self.lo(), self.hi());
            self.start = self.start.clamp(lo - self.span * 0.2, lo.max(hi) + self.span * 0.2);
        }
    }

    /// An eased jump to `start` (the end when None) and `span`.
    pub fn animate_to(&mut self, start: Option<f64>, span: Option<f64>, secs: f64) {
        self.velocity = 0.0;
        let to_span = self.clamp_span(span.unwrap_or(self.span));
        let hi = self.count as f64 + self.right_pad + self.right_room - to_span;
        let to_start = start.unwrap_or(hi).clamp(0f64.min(hi) - self.left_room, hi);
        self.anim = Some(Anim {
            from: (self.start, self.span),
            to: (to_start, to_span),
            t: 0.0,
            dur: secs.max(0.01),
        });
    }

    /// Advances inertia, edge springs and jumps by `dt` seconds; true while it moves.
    pub fn tick(&mut self, dt: f64) -> bool {
        if self.dragging {
            return false;
        }
        if let Some(mut a) = self.anim {
            a.t = (a.t + dt / a.dur).min(1.0);
            let e = 1.0 - (1.0 - a.t).powi(3);
            self.start = a.from.0 + (a.to.0 - a.from.0) * e;
            self.span = a.from.1 + (a.to.1 - a.from.1) * e;
            self.anim = if a.t < 1.0 { Some(a) } else { None };
            return true;
        }
        let mut moved = false;
        if self.velocity.abs() > 1e-3 {
            self.start += self.velocity * dt;
            self.velocity *= (-4.2 * dt).exp();
            if self.velocity.abs() < self.span * 0.004 {
                self.velocity = 0.0;
            }
            moved = true;
        }
        let (lo, hi) = (self.lo(), self.hi());
        let target = if self.start < lo {
            Some(lo)
        } else if self.start > hi {
            Some(hi)
        } else {
            None
        };
        if let Some(tg) = target {
            self.velocity *= (-18.0 * dt).exp();
            self.start += (tg - self.start) * (1.0 - (-12.0 * dt).exp());
            if (tg - self.start).abs() < self.span * 0.0005 {
                self.start = tg;
            }
            moved = true;
        }
        moved
    }

    /// The items at least partly on screen: (first, last), both inclusive.
    pub fn visible(&self) -> Option<(usize, usize)> {
        if self.count == 0 {
            return None;
        }
        let a = self.start.floor().max(0.0) as usize;
        let b =
            ((self.start + self.span).ceil() as i64 - 1).clamp(0, self.count as i64 - 1) as usize;
        (a <= b).then_some((a.min(self.count - 1), b))
    }
}

/// A range that eases towards its target.
#[derive(Debug, Clone, Copy, Default)]
pub struct Smooth {
    pub lo: f64,
    pub hi: f64,
    t_lo: f64,
    t_hi: f64,
    set: bool,
}

impl Smooth {
    pub fn is_set(&self) -> bool {
        self.set
    }
    pub fn target(&mut self, lo: f64, hi: f64, snap: bool) {
        self.t_lo = lo;
        self.t_hi = hi;
        if !self.set || snap {
            self.lo = lo;
            self.hi = hi;
            self.set = true;
        }
    }
    pub fn targets(&self) -> (f64, f64) {
        (self.t_lo, self.t_hi)
    }
    pub fn settled(&self) -> bool {
        let eps = (self.t_hi - self.t_lo).abs() * 0.001 + 1e-12;
        (self.lo - self.t_lo).abs() < eps && (self.hi - self.t_hi).abs() < eps
    }
    /// True while it still moves.
    pub fn tick(&mut self, dt: f64) -> bool {
        if self.settled() {
            self.lo = self.t_lo;
            self.hi = self.t_hi;
            return false;
        }
        let k = 1.0 - (-14.0 * dt).exp();
        self.lo += (self.t_lo - self.lo) * k;
        self.hi += (self.t_hi - self.hi) * k;
        true
    }
}

/// A single value easing towards its target (the P&F view's middle level).
#[derive(Debug, Clone, Copy, Default)]
pub struct Ease {
    pub v: f64,
    pub to: f64,
    set: bool,
}

impl Ease {
    pub fn is_set(&self) -> bool {
        self.set
    }
    pub fn target(&mut self, to: f64, snap: bool) {
        self.to = to;
        if !self.set || snap {
            self.v = to;
            self.set = true;
        }
    }
    pub fn tick(&mut self, dt: f64) -> bool {
        if (self.to - self.v).abs() < 0.02 {
            self.v = self.to;
            return false;
        }
        self.v += (self.to - self.v) * (1.0 - (-10.0 * dt).exp());
        true
    }
}
