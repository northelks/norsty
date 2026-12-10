//! The strategy and agent places (`nrs_lab.dart`, `runs_panel.dart`, `run_journal.dart`,
//! `backtesting.dart`, `agents_hub.dart`, `agents_overview.dart`, `agents_screen.dart`,
//! `agent_kit.dart`, `past_agents_dialog.dart`, `knowledge_screen.dart`,
//! `research_screen.dart`, `sync_lab_window.dart`, `pnf_grid_view.dart`,
//! `gallery_screen.dart`) and the component gallery.

use std::rc::Rc;

use gpui::{AnyElement, Context, MouseButton, Window, div, prelude::*, px, relative};
use nt_charts::{CandleOpts, CandleSnap, PnfOpts, PnfSnap, small};
use nt_data::Tf;

use nt_kit::theme::{self as t, cap, num};
use nt_kit::{
    BadgeKind, Icon, badge, btn, checkbox, chip, heading, icon, segmented, slider, toggle,
};

use super::page::{Page, scroll};
use crate::shell;

// ── Agents ─────────────────────────────────────────────────────────────────

// ── Layouts: P&F and candles in sync ───────────────────────────────────────

pub fn layouts(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let tfs = [Tf::M5, Tf::H1, Tf::D1, Tf::W1];
    let ti = p.num("tf", 2.0) as usize;
    let tf = tfs[ti.min(3)];
    let h = p.h(cx);
    let s = h.symbol.clone();
    let bars = Rc::new(h.world.bars(&s, tf, false));
    let px_now = h.world.px(&s);
    let po = PnfOpts { analysis: true, max_cell: 10.0, ..Default::default() };
    let built = Rc::new(std::cell::RefCell::new(nt_charts::pnf::build(&bars, &po)));
    let col = p.picked;
    let highlight = col.and_then(|c| {
        let b = built.borrow();
        let cl = b.as_ref()?.chart.columns.get(c)?;
        Some((bars.get(cl.i0)?.t, bars.get(cl.i1)?.t))
    });
    let geo_p: Rc<std::cell::Cell<nt_charts::PnfGeo>> = p.geo_cell();
    let geo2 = geo_p.clone();
    let csnap = Rc::new(CandleSnap {
        bars: bars.clone(),
        tf: Some(tf),
        px: px_now,
        highlight,
        ..Default::default()
    });
    let psnap =
        Rc::new(PnfSnap { bars: bars.clone(), px: px_now, picked: col, ..Default::default() });
    let copts = Rc::new(CandleOpts { span: 200.min(bars.len()), ..Default::default() });
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(8.))
                .child(cap(
                    format!("{s} · CLICK A COLUMN: ITS BARS LIGHT ON THE CANDLES"),
                    9.5,
                    t::faint(),
                ))
                .child(div().flex_1())
                .child(segmented(
                    "lay-tf",
                    &["5M", "1H", "1D", "1W"],
                    ti.min(3),
                    cx.listener(|p, i: &usize, _, cx| {
                        p.nums.insert("tf", *i as f64);
                        p.picked = None;
                        cx.notify();
                    }),
                )),
        )
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .gap(px(10.))
                .p(px(8.))
                .child(
                    div()
                        .id("lay-pnf")
                        .flex_1()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, e: &gpui::MouseDownEvent, _, cx| {
                                p.picked = geo2.get().col_at(f32::from(e.position.x));
                                cx.notify();
                            }),
                        )
                        .child(nt_charts::pnf(psnap, built, Rc::new(po), geo_p)),
                )
                .child(div().flex_1().flex().child(nt_charts::candles(
                    csnap,
                    copts,
                    Rc::default(),
                ))),
        )
        .into_any_element()
}

/// The P&F grid: one symbol in many boxes and reversals at once.
pub fn pnf_grid(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    let s = h.symbol.clone();
    let bars = Rc::new(h.world.bars(&s, Tf::D1, false));
    let px_now = h.world.px(&s);
    let boxes = [0.5, 1.0, 2.0];
    let revs = [1, 2, 3];
    div()
        .size_full()
        .p(px(8.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(cap(
            format!("{s} · BOX × REVERSAL · CLICK ONE TO USE IT ON THE MARKET"),
            9.5,
            t::faint(),
        ))
        .children(revs.iter().map(|r| {
            let bars = bars.clone();
            div().flex_1().flex().gap(px(6.)).children(boxes.iter().map(move |b| {
                let po = PnfOpts {
                    box_size: *b,
                    reversal: *r,
                    analysis: false,
                    axis: false,
                    max_cell: 8.0,
                    ..Default::default()
                };
                let built = Rc::new(std::cell::RefCell::new(nt_charts::pnf::build(&bars, &po)));
                let snap =
                    Rc::new(PnfSnap { bars: bars.clone(), px: px_now, ..Default::default() });
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(t::c(0.12))
                    .child(cap(format!("{b}% × {r}"), 9.0, t::dim()))
                    .child(div().flex_1().flex().child(nt_charts::pnf(
                        snap,
                        built,
                        Rc::new(po),
                        Rc::default(),
                    )))
            }))
        }))
        .into_any_element()
}

// ── galleries ──────────────────────────────────────────────────────────────

pub fn gallery(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    let d = h.world.daily("NVDA");
    let closes: Vec<f64> = d.iter().rev().take(250).rev().map(|b| b.c).collect();
    let eq: Vec<f64> = h.world.runs.first().map(|r| r.equity.clone()).unwrap_or_default();
    let rets: Vec<f64> = d.windows(2).map(|w| (w[1].c / w[0].c - 1.0) * 100.0).collect();
    let days: Vec<(i64, f64)> = d
        .iter()
        .rev()
        .take(250)
        .map(|b| (nt_data::cal::ny_day(b.t), b.c / b.o - 1.0))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let tile = |title: &str, el: AnyElement| {
        div()
            .w(relative(0.32))
            .h(px(230.))
            .p(px(8.))
            .border_1()
            .border_color(t::c(0.12))
            .flex()
            .flex_col()
            .child(cap(title.to_uppercase(), 9.5, t::dim()))
            .child(div().flex_1().child(el))
    };
    scroll(
        "gallery",
        div()
            .flex()
            .flex_wrap()
            .gap(px(10.))
            .child(tile(
                "Line",
                small::lines(vec![(closes.clone(), t::acc_hi())], false, true).into_any_element(),
            ))
            .child(tile("Equity and drawdown", small::equity(eq, None).into_any_element()))
            .child(tile(
                "Bars",
                small::bars(
                    vec![
                        ("A".into(), 3.0),
                        ("B".into(), -1.5),
                        ("C".into(), 2.2),
                        ("D".into(), 0.7),
                    ],
                    false,
                )
                .into_any_element(),
            ))
            .child(tile(
                "Radar",
                small::radar(vec![
                    ("ONE".into(), 0.8),
                    ("TWO".into(), 0.4),
                    ("THREE".into(), 0.6),
                    ("FOUR".into(), 0.9),
                    ("FIVE".into(), 0.3),
                ])
                .into_any_element(),
            ))
            .child(tile("Calendar heat map", small::calendar(days).into_any_element()))
            .child(tile("Histogram", small::histogram(rets, 40, Some(0.0)).into_any_element()))
            .child(tile(
                "Donut",
                small::donut(vec![("A".into(), 3.0), ("B".into(), 2.0), ("C".into(), 1.0)])
                    .into_any_element(),
            ))
            .child(tile(
                "Sparkline",
                nt_kit::spark(closes, t::acc_hi(), 300.0, 60.0).into_any_element(),
            ))
            .child(tile(
                "Rings and meters",
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(nt_kit::ring(0.62, "Used", "of limit", 0.75, 90.0))
                    .child(div().w(px(120.)).child(nt_kit::segbar(0.4, 20, 8.0, t::acc())))
                    .into_any_element(),
            )),
    )
}

/// The component gallery (`--gallery`): every kit part in its states.
pub fn kit(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let field = p.input("kit-field", "a text field (IME, undo, selection)", "", cx);
    let err = p.input("kit-err", "an error state", "wrong", cx);
    err.update(cx, |i, _| i.error = Some("an error".into()));
    let on = p.flag("k-toggle");
    let chk = p.flag("k-check");
    let v = p.num("k-slider", 0.4);
    let seg = p.num("k-seg", 1.0) as usize;
    scroll(
        "kit",
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(heading("Buttons"))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(btn("k1", "Normal"))
                    .child(btn("k2", "Primary").primary())
                    .child(btn("k3", "Danger").danger())
                    .child(btn("k4", "Active").active(true))
                    .child(btn("k5", "Disabled").disabled(true))
                    .child(btn("k6", "Icon").icon(Icon::Play))
                    .child(btn("k7", "Key").kbd("⌘K"))
                    .child(btn("k8", "Ghost").ghost())
                    .child(btn("k9", "Small").small()),
            )
            .child(heading("Switches"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(toggle(
                        "kt",
                        on,
                        cx.listener(|p, v: &bool, _, cx| {
                            p.flags.insert("k-toggle", *v);
                            cx.notify();
                        }),
                    ))
                    .child(checkbox(
                        "kc",
                        chk,
                        "A check box",
                        cx.listener(|p, v: &bool, _, cx| {
                            p.flags.insert("k-check", *v);
                            cx.notify();
                        }),
                    ))
                    .child(segmented(
                        "ks",
                        &["One", "Two", "Three"],
                        seg,
                        cx.listener(|p, i: &usize, _, cx| {
                            p.nums.insert("k-seg", *i as f64);
                            cx.notify();
                        }),
                    ))
                    .child(div().w(px(200.)).child(slider(
                        "ksl",
                        v,
                        0.0,
                        1.0,
                        0.05,
                        cx.listener(|p, v: &f64, _, cx| {
                            p.nums.insert("k-slider", *v);
                            cx.notify();
                        }),
                    )))
                    .child(num(format!("{v:.2}"), 11.0, t::dim())),
            )
            .child(heading("Fields"))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(div().w(px(320.)).child(field))
                    .child(div().w(px(200.)).child(err)),
            )
            .child(heading("Badges and chips"))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(badge("info", BadgeKind::Info))
                    .child(badge("ok", BadgeKind::Ok))
                    .child(badge("warn", BadgeKind::Warn))
                    .child(badge("bad", BadgeKind::Bad))
                    .child(badge("stale", BadgeKind::Stale))
                    .child(badge("preview", BadgeKind::Preview))
                    .child(badge("experimental", BadgeKind::Experimental))
                    .child(chip("kch1", "chip", false, Some(t::acc_hi())))
                    .child(chip("kch2", "active chip", true, None))
                    .child(nt_kit::kbd("⇧⌘P")),
            )
            .child(heading("Progress, loaders, empty"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .w(px(400.))
                    .child(nt_kit::progress(Some(0.62), t::acc_hi()))
                    .child(nt_kit::progress(None, t::acc()))
                    .child(
                        div()
                            .flex()
                            .gap(px(24.))
                            .child(nt_kit::pnf_loader(
                                "kit-pnf-a",
                                None,
                                60.0,
                                Some("Loading…".into()),
                            ))
                            .child(nt_kit::pnf_loader(
                                "kit-pnf-b",
                                Some(0.6),
                                60.0,
                                Some("60%".into()),
                            )),
                    )
                    .child(div().h(px(80.)).child(nt_kit::empty(
                        "Nothing here",
                        "an empty state says what is missing and what to do",
                    ))),
            )
            .child(heading("Icons"))
            .child(
                div().flex().flex_wrap().gap(px(10.)).children(
                    [
                        Icon::Close,
                        Icon::Min,
                        Icon::Max,
                        Icon::Restore,
                        Icon::Detach,
                        Icon::Plus,
                        Icon::Minus,
                        Icon::Check,
                        Icon::Search,
                        Icon::Bell,
                        Icon::Gear,
                        Icon::User,
                        Icon::Play,
                        Icon::Pause,
                        Icon::Stop,
                        Icon::Rewind,
                        Icon::Forward,
                        Icon::Clock,
                        Icon::Chart,
                        Icon::Candles,
                        Icon::Pnf,
                        Icon::List,
                        Icon::Grid,
                        Icon::Book,
                        Icon::Agent,
                        Icon::Brain,
                        Icon::News,
                        Icon::Calendar,
                        Icon::Options,
                        Icon::Company,
                        Icon::Scanner,
                        Icon::Tape,
                        Icon::Season,
                        Icon::Brief,
                        Icon::Layouts,
                        Icon::System,
                        Icon::Account,
                        Icon::Runs,
                        Icon::Code,
                        Icon::Terminal,
                        Icon::Star,
                        Icon::Warning,
                        Icon::Info,
                        Icon::Lock,
                        Icon::Copy,
                        Icon::Export,
                        Icon::Filter,
                        Icon::Sort,
                        Icon::Link,
                        Icon::Eye,
                        Icon::Kill,
                        Icon::Flag,
                        Icon::Keyboard,
                        Icon::Wall,
                        Icon::Lab,
                    ]
                    .into_iter()
                    .map(|i| icon(i, 20.0, t::acc_hi())),
                ),
            )
            .child(heading("Toasts"))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(btn("kt1", "Info toast").small().on_click(|_, _, cx| {
                        shell::toast(cx, "Info", "a plain toast", nt_kit::overlay::ToastKind::Info)
                    }))
                    .child(btn("kt2", "Important toast").small().danger().on_click(|_, _, cx| {
                        shell::toast(
                            cx,
                            "Important",
                            "breathes twice in red",
                            nt_kit::overlay::ToastKind::Important,
                        )
                    })),
            ),
    )
}
