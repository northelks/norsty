//! Help: the about box, the manual links, feedback.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use norsty_ui::theme::{self as t, cap, num};
use norsty_ui::{Icon, btn, kv};

use super::page::{Page, scroll};

pub fn about(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let h = p.h(cx);
    scroll(
        "about",
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().items_end().gap(px(14.)).child(t::big("N", 72.0, t::acc())).child(div().flex().flex_col().child(cap("NORSTY TERMINAL", 18.0, t::text())).child(num(format!("{} · Rust · GPUI 0.2.2", env!("CARGO_PKG_VERSION")), 11.0, t::dim()))))
            .child(div().flex().flex_wrap().gap(px(20.)).child(kv("DATA", if h.world.demo { "the demo market (synthetic)" } else { "your Alpaca paper · the local store" }, t::text())).child(kv("SYMBOLS", h.world.symbols.len().to_string(), t::text())).child(kv("ACCOUNT", "PAPER", t::text())).child(kv("AGENTS", h.agents.len().to_string(), t::text())))
            .child(t::body("A terminal for quant development: write a strategy in Rust, test it on history, look into every decision and run it on Alpaca paper. Agents help with the research and check it. Open source, MIT or Apache-2.0, at norsty.org.", 12.0, t::text_a(0.85)))
            .child(t::body("Fonts: Rajdhani and Share Tech Mono (SIL OFL). Text field adapted from GPUI's input example (Apache-2.0).", 10.5, t::faint())),
    )
}

pub fn manual(_p: &mut Page, _w: &mut Window, _cx: &mut Context<Page>) -> AnyElement {
    let books = [
        ("Norsty Terminal", "norsty.org: what it is and how it works", "https://norsty.org/"),
        (
            "The source",
            "github.com/northelks/norsty: the README, AGENTS.md and docs",
            "https://github.com/northelks/norsty",
        ),
    ];
    scroll(
        "manual",
        div().flex().flex_col().gap(px(6.)).children(books.into_iter().enumerate().map(
            |(i, (a, b, url))| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .p(px(8.))
                    .border_1()
                    .border_color(t::c(0.12))
                    .child(norsty_ui::icon(Icon::Book, 14.0, t::acc_hi()))
                    .child(
                        div()
                            .flex_1()
                            .child(cap(a.to_uppercase(), 11.0, t::text()))
                            .child(t::body(b, 11.0, t::dim())),
                    )
                    .child(
                        btn(("man", i), "Open").small().on_click(move |_, _, _| nt_mac::open(url)),
                    )
            },
        )),
    )
}

pub fn feedback(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let inp = p.input("fb", "What worked, what did not…", "", cx);
    inp.update(cx, |i, _| i.multiline = true);
    let text = p.text("fb");
    scroll(
        "feedback",
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(t::body("Feedback goes to a local file you can attach to an issue; the terminal sends nothing by itself.", 11.5, t::text_a(0.8)))
            .child(inp)
            .child(btn("fb-save", "Save").primary().disabled(text.trim().is_empty()).on_click(move |_, _, cx| {
                let path = crate::prefs::dir().join("feedback.md");
                let prev = std::fs::read_to_string(&path).unwrap_or_default();
                let saved = std::fs::create_dir_all(crate::prefs::dir()).and_then(|()| {
                    std::fs::write(&path, format!("{prev}\n## {}\n\n{}\n", crate::data::now(), text))
                });
                match saved {
                    Ok(()) => crate::shell::toast(cx, "Saved", &path.display().to_string(), norsty_ui::overlay::ToastKind::Ok),
                    Err(e) => crate::shell::toast(cx, "Not saved", &e.to_string(), norsty_ui::overlay::ToastKind::Warn),
                }
            })),
    )
}
