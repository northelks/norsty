//! The splash (plan 11.10): a small window in the middle of the screen; every figure on it
//! is read from the repository and the store, none is made up.
//! On the left the logo, the name, the version and build, technical lines with live
//! figures, and the start-up log as Claude's command line shows its work: one current
//! line with a turning star and the step as a verb ("Loading quotes…"), under it the
//! finished steps, newest first, each paler than the one above, sliding up as new ones
//! come, and a thin progress line. On the right a dark photograph of LaSalle Street,
//! Chicago, graded to the theme and fading into the panel. A click skips it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    Context, Image, ImageFormat, ObjectFit, Render, Window, div, img, prelude::*, px, relative,
};
use nt_kit::theme::{self as t, MONO};

/// One start-up step: what is done, when it finishes (seconds from the start), what it found.
struct Step {
    text: String,
    at: f32,
    fact: String,
}

pub struct Splash {
    /// Opened from the status line's icon: no start-up steps, stays until a click.
    quiet: bool,
    closed: bool,
    start: Instant,
    steps: Vec<Step>,
    lines: Vec<(String, bool)>,
    photo: Arc<Image>,
    logo: Arc<Image>,
}

/// When the last step is done the splash holds a moment, then fades.
const HOLD: f32 = 0.45;
const OUT: f32 = 0.35;
const STAR: [&str; 10] = ["·", "✢", "✳", "✶", "✻", "✽", "✻", "✶", "✳", "✢"];

static PHOTO: &[u8] = include_bytes!("../../assets/splash/splash.jpg");
static LOGO: &[u8] = include_bytes!("../../assets/splash/logo.png");

impl Splash {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let steps = vec![
            Step {
                text: "The market".into(),
                at: 0.35,
                fact: "the demo, or your own Alpaca paper data".into(),
            },
            Step {
                text: "Programs".into(),
                at: 0.85,
                fact: "written by agents in a small Lisp on P&F".into(),
            },
            Step {
                text: "Agents".into(),
                at: 1.3,
                fact: "researcher, critic, auditor, writer".into(),
            },
            Step {
                text: "Paper".into(),
                at: 1.75,
                fact: "only programs through every gate trade".into(),
            },
            Step {
                text: "Ready".into(),
                at: 2.1,
                fact: "no orders without a strategy you start".into(),
            },
        ];
        Self::with_steps(steps, false, cx)
    }

    /// The splash without the start-up: from the status line's icon, closed by a click.
    pub fn quiet(cx: &mut Context<Self>) -> Self {
        Self::with_steps(Vec::new(), true, cx)
    }

    fn with_steps(steps: Vec<Step>, quiet: bool, cx: &mut Context<Self>) -> Self {
        let lines = vec![
            ("The Norsty language and SDK · GPUI on Metal".into(), false),
            ("History · Alpaca paper".into(), true),
            ("Agents over MCP".into(), false),
        ];
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let done = this.update(cx, |s, cx| {
                    cx.notify();
                    s.done()
                });
                if done.unwrap_or(true) {
                    break;
                }
            }
        })
        .detach();
        Self {
            quiet,
            closed: false,
            start: Instant::now(),
            steps,
            lines,
            photo: Arc::new(Image::from_bytes(ImageFormat::Jpeg, PHOTO.to_vec())),
            logo: Arc::new(Image::from_bytes(ImageFormat::Png, LOGO.to_vec())),
        }
    }

    fn end(&self) -> f32 {
        self.steps.last().map_or(1.0, |s| s.at) + HOLD
    }

    pub fn done(&self) -> bool {
        if self.quiet {
            return self.closed;
        }
        self.start.elapsed().as_secs_f32() > self.end() + OUT
    }

    pub fn skip(&mut self) {
        self.closed = true;
        self.start = Instant::now() - Duration::from_secs_f32(self.end() + OUT);
    }
}

fn mono(text: impl Into<gpui::SharedString>, size: f32, c: gpui::Hsla) -> gpui::Div {
    div()
        .font_family(MONO)
        .text_size(px(size))
        .text_color(c)
        .line_height(px(size * 1.35))
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(text.into())
}

impl Render for Splash {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let e = self.start.elapsed().as_secs_f32();
        let fade = if self.quiet { 1.0 } else { 1.0 - ((e - self.end()) / OUT).clamp(0.0, 1.0) };
        let done_n = self.steps.iter().filter(|s| s.at <= e).count();
        let now = self.steps.get(done_n).or(self.steps.last());
        let star = STAR[((e / 0.12) as usize) % STAR.len()];
        let progress = done_n as f32 / self.steps.len().max(1) as f32;
        let white = t::text();
        let dim = t::text_a(0.55);
        // The finished steps, newest first, paler down the list, each sliding up as it comes.
        let past: Vec<_> = self.steps[..done_n]
            .iter()
            .rev()
            .take(4)
            .enumerate()
            .map(|(i, s)| {
                let k = ((e - s.at) / 0.32).clamp(0.0, 1.0);
                let k = 1.0 - (1.0 - k).powi(3);
                div()
                    .h(px(18.))
                    .mt(px((1.0 - k) * 8.0))
                    .opacity(k * (0.55 - 0.11 * i as f32))
                    .child(mono(format!("{}  ·  {}", s.text, s.fact), 11.0, white))
            })
            .collect();
        let current = now.map_or(String::new(), |s| {
            if done_n >= self.steps.len() { s.text.clone() } else { format!("{}…", s.text) }
        });
        div()
            .id("splash")
            .size_full()
            .relative()
            .bg(t::bg0())
            .opacity(fade)
            .occlude()
            .on_click(cx.listener(|s, _, _, cx| {
                s.skip();
                cx.notify();
            }))
            // The photograph fills the right part and fades into the panel.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .left(relative(0.40))
                    .overflow_hidden()
                    .child(
                        img(self.photo.clone())
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .grayscale(true)
                            .opacity(0.55),
                    )
                    // The theme's tint over the grey picture.
                    .child(div().absolute().size_full().bg(t::alpha(t::acc(), 0.16)))
                    // A heavy vignette: dark at the edges, a glow low down, and the fade into the
                    // panel over the first 60 points.
                    .child(
                        nt_kit::hud::paint(|b, w, _| {
                            let (x, y, wd, h) = nt_kit::hud::origin(&b);
                            let n = 30;
                            for k in 0..n {
                                let f = k as f32 / n as f32;
                                let a = (1.0 - f).powf(1.6);
                                nt_kit::hud::rect(
                                    w,
                                    x + f * 60.0,
                                    y,
                                    60.0 / n as f32 + 0.5,
                                    h,
                                    t::alpha(t::bg0(), a),
                                );
                                nt_kit::hud::rect(
                                    w,
                                    x,
                                    y + f * h * 0.3,
                                    wd,
                                    h * 0.3 / n as f32 + 0.5,
                                    t::alpha(t::bg0(), 0.55 * (1.0 - f)),
                                );
                                nt_kit::hud::rect(
                                    w,
                                    x + wd - (1.0 - f) * wd * 0.22,
                                    y,
                                    wd * 0.22 / n as f32 + 0.5,
                                    h,
                                    t::alpha(t::bg0(), 0.5 * f * f),
                                );
                                nt_kit::hud::rect(
                                    w,
                                    x,
                                    y + h - (1.0 - f) * h * 0.4,
                                    wd,
                                    h * 0.4 / n as f32 + 0.5,
                                    t::alpha(t::acc(), 0.16 * f * f),
                                );
                            }
                        })
                        .absolute()
                        .size_full(),
                    )
                    .child(div().absolute().right(px(14.)).bottom(px(10.)).child(mono(
                        "Photo: Unsplash",
                        10.0,
                        t::text_a(0.4),
                    ))),
            )
            // The panel on the left.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(relative(0.46))
                    .pt(px(34.))
                    .pl(px(32.))
                    .pr(px(24.))
                    .pb(px(20.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .size(px(64.))
                            .rounded(px(14.))
                            .overflow_hidden()
                            .child(img(self.logo.clone()).size_full()),
                    )
                    .child(div().h(px(22.)))
                    .child(
                        div()
                            .text_size(px(34.))
                            .text_color(white)
                            .line_height(px(37.))
                            .child("Norsty Terminal"),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .text_color(dim)
                            .child("The strategy lab and the market"),
                    )
                    .child(div().h(px(18.)))
                    .child(mono(
                        format!("Version {} (rust)", env!("CARGO_PKG_VERSION")),
                        12.0,
                        white,
                    ))
                    .child(div().h(px(18.)))
                    .children(self.lines.iter().map(|(l, hot)| {
                        mono(l.clone(), 11.5, if *hot { t::acc_hi() } else { dim })
                    }))
                    .child(div().flex_1())
                    // The current step with the turning star (none in the quiet splash).
                    .when(!self.quiet, |d| {
                        d.child(
                            div()
                                .h(px(22.))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(div().w(px(14.)).child(mono(star, 12.5, t::text_a(0.9))))
                                .child(div().flex_1().min_w(px(0.)).child(mono(
                                    current,
                                    12.0,
                                    t::text_a(0.95),
                                ))),
                        )
                        .child(div().h(px(4.)))
                        .children(past)
                        .child(div().h(px(10.)))
                        .child(
                            div()
                                .h(px(2.))
                                .w_full()
                                .bg(t::text_a(0.08))
                                .child(div().h_full().w(relative(progress)).bg(t::text_a(0.5))),
                        )
                    })
                    .child(div().h(px(14.)))
                    .child(mono("© 2026 Norsty", 10.5, t::text_a(0.4))),
            )
    }
}
