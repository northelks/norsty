//! Diagnostics (⌘⌥D): the frame interval with its last 120 and how long each view takes to
//! build (the slowest first, a bar each). It redraws itself every half second while
//! open. The flame is the slowest frame of the last few seconds, its view spans by start
//! (`nt_kit::diag::span`); ⌥-click anywhere is the pixel inspector (`shell.rs`).

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use nt_kit::theme::{self as t, cap, num};

use super::page::{Page, scroll};

fn heading(s: &str) -> gpui::Div {
    div().pt(px(10.)).pb(px(4.)).child(cap(s, 9.5, t::dim()))
}

pub fn diagnostics(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    // Keep the numbers moving while the place is open.
    if !p.flag("diag-timer") {
        p.flags.insert("diag-timer", true);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
    }
    let frames = nt_kit::diag::frames();
    let mean = frames.iter().sum::<f32>() / frames.len().max(1) as f32;
    let worst = frames.iter().copied().fold(0.0, f32::max);
    let mut body = div().flex().flex_col().gap(px(2.));
    body = body.child(heading("FRAME")).child(
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(num(
                format!("{mean:.1} ms mean · {worst:.1} ms worst · {} frames", frames.len()),
                11.0,
                if worst > 33.0 { t::alert() } else { t::text() },
            ))
            .when(frames.len() > 1, |d| {
                d.child(nt_kit::hud::spark(
                    frames.iter().map(|x| f64::from(*x)).collect(),
                    t::acc(),
                    320.0,
                    28.0,
                ))
            }),
    );
    body = body.child(heading("BUILD BY VIEW · MEAN AND WORST OF THE LAST 120"));
    let views = nt_kit::diag::views();
    let top = views.first().map_or(1.0, |v| v.1.max(0.01));
    for (name, mean, worst) in views {
        body =
            body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(150.)).child(num(name.to_string(), 10.5, t::text_a(0.8))))
                    .child(div().w(px(260.)).h(px(10.)).bg(t::c(0.06)).child(
                        div().h_full().w(px(260.0 * (mean / top).clamp(0.0, 1.0))).bg(t::acc()),
                    ))
                    .child(num(format!("{mean:.2} ms · worst {worst:.1}"), 10.0, t::text_a(0.7))),
            );
    }
    body = body.child(heading("FLAME · THE SLOWEST FRAME OF THE LAST 5 S"));
    body = body.child(flame());
    scroll("diagnostics", body)
}

/// The spans of the slowest recent frame: a bar each, placed by start and length, a row per
/// depth; the name shows where the bar is wide enough.
fn flame() -> AnyElement {
    const W: f32 = 640.0;
    const ROW: f32 = 16.0;
    let f = nt_kit::diag::flame();
    if f.rows.is_empty() {
        return num("no spans yet".to_string(), 10.5, t::text_a(0.7)).into_any_element();
    }
    let total = f.ms.max(0.01);
    let depth = f.rows.iter().map(|r| r.depth).max().unwrap_or(0) + 1;
    let mut lane = div().relative().w(px(W)).h(px(ROW * depth as f32)).bg(t::c(0.03));
    for r in &f.rows {
        let x = W * r.start / total;
        let w = (W * r.ms / total).max(1.0);
        let hot = r.ms > 8.0;
        let bar = div()
            .absolute()
            .left(px(x))
            .top(px(ROW * r.depth as f32))
            .w(px(w))
            .h(px(ROW - 2.0))
            .bg(if hot { t::alert() } else { t::acc() })
            .opacity(0.35 + 0.65 * (r.ms / total).clamp(0.0, 1.0))
            .overflow_hidden()
            .px(px(3.))
            .when(w > 48.0, |d| d.child(num(format!("{} {:.1}", r.name, r.ms), 9.0, t::text())));
        lane = lane.child(bar);
    }
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(lane)
        .child(num(
            format!("{:.1} ms from the first span to the last · {} spans", f.ms, f.rows.len()),
            10.0,
            t::text_a(0.7),
        ))
        .into_any_element()
}
