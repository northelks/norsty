//! The component gallery (dev builds): the catalogue of what `norsty_ui` gives a screen.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use norsty_ui::list::{cell, col, list, rest, row};
use norsty_ui::theme::{self as t, num};
use norsty_ui::{
    BadgeKind, Icon, badge, btn, checkbox, chip, heading, icon, segmented, slider, toggle,
};

use super::page::{Page, scroll};
use crate::shell;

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
                    .child(btn("k2c", "Call").icon(Icon::Play).call())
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
                    .child(norsty_ui::kbd("⇧⌘P")),
            )
            .child(heading("Progress, loaders, empty"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .w(px(400.))
                    .child(norsty_ui::progress(Some(0.62), t::acc_hi()))
                    .child(norsty_ui::progress(None, t::acc()))
                    .child(
                        div()
                            .flex()
                            .gap(px(24.))
                            .child(norsty_ui::candle_loader(
                                "kit-loader-a",
                                None,
                                60.0,
                                Some("Loading…".into()),
                            ))
                            .child(norsty_ui::candle_loader(
                                "kit-loader-b",
                                Some(0.6),
                                60.0,
                                Some("60%".into()),
                            )),
                    )
                    .child(div().h(px(80.)).child(norsty_ui::empty(
                        "Nothing here",
                        "an empty state says what is missing and what to do",
                    ))),
            )
            .child(heading("Panels"))
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .child(div().w(px(300.)).child(norsty_ui::frame(
                        "A frame",
                        Some("code".into()),
                        None,
                        t::body("a region of the desk", 11.0, t::dim()),
                    )))
                    .child(norsty_ui::card(t::acc()).w(px(200.)).child(norsty_ui::kv(
                        "A CARD",
                        "103.7k",
                        t::text(),
                    )))
                    .child(
                        div()
                            .flex_1()
                            .child(norsty_ui::section("A section"))
                            .child(norsty_ui::fact("A fact", "what it says", t::text()))
                            .child(norsty_ui::field_row(
                                "A setting",
                                Some("and its hint".into()),
                                btn("kr", "Change").small(),
                                t::Reg::Calm,
                            )),
                    ),
            )
            .child(heading("A list"))
            .child(list(
                &[col("stock", 80.), col("price", 90.), rest("why")],
                [("NVDA", 181.25, "in the best tenth"), ("KO", 70.1, "left: below the line")]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (symbol, price, why))| {
                        row([
                            cell(symbol, t::acc_hi()),
                            cell(t::fmt_px(price), t::text()),
                            cell(why, t::dim()),
                        ])
                        .picked(p.picked == Some(i))
                        .on_click(
                            ("kit-row", i),
                            cx.listener(move |p, _, _, cx| {
                                p.picked = Some(i);
                                cx.notify();
                            }),
                        )
                    }),
            ))
            .child(heading("Entries of a side list, code"))
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .child(
                        div()
                            .w(px(240.))
                            .child(norsty_ui::entry(
                                "ke1",
                                "momentum",
                                "the strongest of the year",
                                Some(("on paper".into(), t::paper())),
                                t::mvp(),
                                true,
                            ))
                            .child(norsty_ui::entry(
                                "ke2",
                                "buy_and_hold",
                                "every stock in equal parts",
                                None,
                                t::mvp(),
                                false,
                            )),
                    )
                    .child(norsty_ui::code::snippet(
                        "fn read_market(input: Breadth) -> Posture; // asked once a month",
                        12.0,
                    )),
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
                        shell::toast(
                            cx,
                            "Info",
                            "a plain toast",
                            norsty_ui::overlay::ToastKind::Info,
                        )
                    }))
                    .child(btn("kt2", "Important toast").small().danger().on_click(|_, _, cx| {
                        shell::toast(
                            cx,
                            "Important",
                            "breathes twice in red",
                            norsty_ui::overlay::ToastKind::Important,
                        )
                    })),
            ),
    )
}
