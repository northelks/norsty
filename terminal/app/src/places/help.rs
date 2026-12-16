//! Help: the about box, What's new (this build's changes), the manual links, feedback.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use nt_kit::theme::{self as t, cap, num};
use nt_kit::{Icon, btn, kv};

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
            .child(t::body("A Point & Figure terminal where agents research, write strategies in a small Lisp on P&F and trade them on paper. Open source, MIT or Apache-2.0, at norsty.org.", 12.0, t::text_a(0.85)))
            .child(t::body("Fonts: Rajdhani and Share Tech Mono (SIL OFL). Text field adapted from GPUI's input example (Apache-2.0).", 10.5, t::faint())),
    )
}

/// What a change is.
#[derive(Clone, Copy)]
enum Kind {
    New,
    Changed,
    Fixed,
}

/// One release: its build, its day, a line on it and its changes (kind, glyph, title, text).
struct Release {
    build: &'static str,
    day: &'static str,
    line: &'static str,
    items: &'static [(Kind, Icon, &'static str, &'static str)],
}

const CHANGELOG: &[Release] = &[
    Release {
        build: "build 31",
        day: "1 Dec 2026",
        line: "Claude beside the code, a calmer Lab and a talkative agents console",
        items: &[
            (
                Kind::New,
                Icon::Code,
                "Code and Claude on s",
                "In the Lab, s puts the strategy's code and the Claude CLI in place of the charts; Claude knows the file, its parameters and the last run, and the Lab reruns on every save.",
            ),
            (
                Kind::New,
                Icon::Candles,
                "Every timeframe in the Lab",
                "1M to 1W, intraday bars from the store; 1- to 5-box reversals; zoom with = − and 0.",
            ),
            (
                Kind::Changed,
                Icon::List,
                "Symbols as a drop-down",
                "The run's symbols moved into a drop-down beside the chart switches; the grid button and its window left.",
            ),
            (
                Kind::New,
                Icon::Agent,
                "Talk, log and manage",
                "⌘J: the picked agent in three tabs; repeated log lines fold into ranges; start, pause and stop, tokens spent, skills added and removed.",
            ),
            (
                Kind::New,
                Icon::Clock,
                "The market's day",
                "A click on the New York clock shows the sessions, where we are and the time to the open.",
            ),
            (
                Kind::New,
                Icon::Search,
                "Only real tickers",
                "Watchlists and the strategy code add tickers through a search of Alpaca's tradable list.",
            ),
            (
                Kind::Changed,
                Icon::Gear,
                "Data in Settings",
                "Downloads and the stored data moved into Settings → Data; Edit opens Neovim in kitty or Ghostty, or VS Code.",
            ),
            (
                Kind::Fixed,
                Icon::Pnf,
                "No crash on a new ticker",
                "A P&F view left from a longer chart no longer crashes the Market when the next ticker's columns come.",
            ),
        ],
    },
    Release {
        build: "build 30",
        day: "30 Nov 2026",
        line: "Norsty Terminal: the Lab, the Market and your Alpaca paper account",
        items: &[
            (
                Kind::New,
                Icon::Lab,
                "Norsty Terminal",
                "The app's new name, NorstyTerminal.app: the Lab and the Market.",
            ),
            (
                Kind::Changed,
                Icon::Account,
                "Alpaca paper only",
                "Your Alpaca login in Settings; market data and the paper account; no emulator and no live.",
            ),
            (
                Kind::New,
                Icon::System,
                "Data on request",
                "Nothing downloads by itself: pick a ticker, a kind and months; see the size, delete.",
            ),
            (
                Kind::New,
                Icon::Company,
                "SEC EDGAR",
                "The company's profile, filings and news, fetched when its window opens and again when SEC has a newer report.",
            ),
            (
                Kind::New,
                Icon::Star,
                "Realtime watchlists",
                "The top 30 of a list stream live; the rest update when opened; rows move by arrow or drag.",
            ),
            (
                Kind::New,
                Icon::Agent,
                "Agents as YAML",
                "Agents are files in agents/; positions and orders show their reasons.",
            ),
        ],
    },
    Release {
        build: "build 29",
        day: "29 Nov 2026",
        line: "Diagnostics, themes and the idea board",
        items: &[
            (Kind::New, Icon::System, "Diagnostics", "⌘⌥D: frame times and views."),
            (
                Kind::New,
                Icon::Layouts,
                "Themes and dense mode",
                "Themes as files that reload on save; rows a quarter lower.",
            ),
            (Kind::New, Icon::Grid, "Candle multi-charts", "1×1, 2×2 and 3×2 in the Market (⌘⇧G)."),
            (
                Kind::New,
                Icon::Runs,
                "The trade card",
                "A trade's entry, stop, exit, P&L and closes beside the trade list.",
            ),
            (
                Kind::New,
                Icon::Star,
                "The idea board",
                "Ideas as cards with their mechanism and kill criterion (⌘4).",
            ),
        ],
    },
];

/// A small picture of a change: its glyph on a tile in the kind's colour.
fn tile(kind: Kind, glyph: Icon) -> gpui::Div {
    let c = match kind {
        Kind::New => t::up_c(),
        Kind::Changed => t::acc_hi(),
        Kind::Fixed => t::alert(),
    };
    div()
        .size(px(34.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(t::alpha(c, 0.12))
        .border_1()
        .border_color(t::alpha(c, 0.45))
        .child(nt_kit::icon(glyph, 16.0, c))
}

pub fn whats_new(_p: &mut Page, _w: &mut Window, _cx: &mut Context<Page>) -> AnyElement {
    let version = env!("CARGO_PKG_VERSION");
    scroll(
        "new",
        div().flex().flex_col().gap(px(22.)).children(CHANGELOG.iter().enumerate().map(
            |(i, r)| {
                let (n, c, f) = r.items.iter().fold((0, 0, 0), |a, (k, ..)| match k {
                    Kind::New => (a.0 + 1, a.1, a.2),
                    Kind::Changed => (a.0, a.1 + 1, a.2),
                    Kind::Fixed => (a.0, a.1, a.2 + 1),
                });
                div()
                    .flex()
                    .gap(px(16.))
                    // The release's stamp on the left, the line of releases running down.
                    .child(
                        div()
                            .w(px(120.))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(cap(
                                r.build.to_uppercase(),
                                12.0,
                                if i == 0 { t::acc_hi() } else { t::text_a(0.7) },
                            ))
                            .child(num(r.day, 11.0, t::dim()))
                            .when(i == 0, |d| {
                                d.child(num(version, 9.5, t::faint())).child(
                                    div()
                                        .pt(px(4.))
                                        .child(nt_kit::badge("THIS BUILD", nt_kit::BadgeKind::Ok)),
                                )
                            })
                            .child(
                                div()
                                    .pt(px(6.))
                                    .flex()
                                    .gap(px(6.))
                                    .child(num(format!("+{n}"), 10.5, t::up_c()))
                                    .child(num(format!("~{c}"), 10.5, t::acc_hi()))
                                    .child(num(format!("✓{f}"), 10.5, t::alert())),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .pl(px(16.))
                            .border_l_1()
                            .border_color(t::c(0.14))
                            .child(t::body(r.line, 14.0, t::text()))
                            .children(r.items.iter().map(|(k, g, title, text)| {
                                let label = match k {
                                    Kind::New => "NEW",
                                    Kind::Changed => "CHANGED",
                                    Kind::Fixed => "FIXED",
                                };
                                div().flex().gap(px(12.)).child(tile(*k, *g)).child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.))
                                                .child(cap(title.to_uppercase(), 11.0, t::text()))
                                                .child(cap(label, 8.5, t::faint())),
                                        )
                                        .child(t::body(*text, 11.5, t::text_a(0.75))),
                                )
                            })),
                    )
            },
        )),
    )
}

pub fn manual(_p: &mut Page, _w: &mut Window, _cx: &mut Context<Page>) -> AnyElement {
    let books = [
        ("Norsty Terminal", "norsty.org: what it is and how it works", "https://norsty.org/"),
        ("Point & Figure", "norsty.org/pnf: the book as code", "https://norsty.org/pnf/"),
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
                    .child(nt_kit::icon(Icon::Book, 14.0, t::acc_hi()))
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
                    std::fs::write(&path, format!("{prev}\n## {}\n\n{}\n", nt_data::now(), text))
                });
                match saved {
                    Ok(()) => crate::shell::toast(cx, "Saved", &path.display().to_string(), nt_kit::overlay::ToastKind::Ok),
                    Err(e) => crate::shell::toast(cx, "Not saved", &e.to_string(), nt_kit::overlay::ToastKind::Warn),
                }
            })),
    )
}
