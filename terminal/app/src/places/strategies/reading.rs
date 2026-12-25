//! The code of a strategy, one sheet of it from top to bottom: a line on what it is for, its
//! numbers with fields to change them, then its lines with a short caption where a new step
//! begins. What only Rust needs is folded under them.

use gpui::{AnyElement, ClipboardItem, Context, Hsla, Point, div, prelude::*, px};
use norsty_proto::methods::StrategiesCode;
use norsty_proto::params::{Named, Nothing};
use norsty_proto::strategies::{CodeBlock, CodeFile, StepWord, StrategyCode, StrategyRow};
use norsty_ui::code::{Line, gutter, lines, piece, shared_indent};
use norsty_ui::overlay::{ToastKind, tooltip_view};
use norsty_ui::theme::{self as t, cap, num};
use norsty_ui::{Icon, btn, icon, icon_btn};

use super::super::page::Page;
use super::{Painted, key, numbers, talk};

/// The lines of an open file with their colours.
pub(super) struct Shown {
    /// The steps: the number of the block, its first line and its lines.
    steps: Vec<(usize, usize, Vec<Line>)>,
    /// What is folded, in the order of the file.
    rest: Vec<(usize, Vec<Line>)>,
    /// The spaces all the steps start with.
    shift: usize,
    /// The whole file as it is, for reading nothing but code.
    file: Vec<Line>,
}

const fn folds(word: StepWord) -> bool {
    matches!(word, StepWord::Intent | StepWord::Numbers | StepWord::Rest)
}

/// The word of a caption and its colour; most steps go on from the one before.
fn word(step: StepWord) -> Option<(&'static str, Hsla)> {
    match step {
        StepWord::Given => Some(("GIVEN", t::agent())),
        StepWord::When => Some(("WHEN", t::rust())),
        StepWord::Then => Some(("THEN", t::up_c())),
        StepWord::And | StepWord::Where | StepWord::Intent | StepWord::Numbers | StepWord::Rest => {
            None
        }
    }
}

/// The open strategy's code, over the talk with Claude about it.
pub(super) fn reading(p: &mut Page, open: &StrategyRow, cx: &mut Context<Page>) -> AnyElement {
    if p.lab.reads != open.name {
        p.lab.reads.clone_from(&open.name);
        show(p, 0);
    }
    let name = key("code", &open.name);
    p.fetch_once::<StrategiesCode>(name, &Named { name: open.name.clone() }, cx);
    if let Some(why) = p.failed("written").map(str::to_owned) {
        crate::shell::toast(cx, "The source was not changed", &why, ToastKind::Warn);
        p.forget("written");
    } else if p.read::<Nothing>("written").is_some() {
        p.forget("written");
        p.fetch::<StrategiesCode>(name, &Named { name: open.name.clone() }, cx);
    }
    let Some(code) = p.read::<StrategyCode>(name) else {
        let word = p.failed(name).unwrap_or("reading…").to_owned();
        return div().flex_1().child(norsty_ui::waiting(word)).into_any_element();
    };
    let at = p.lab.file.min(code.files.len().saturating_sub(1));
    let Some(file) = code.files.get(at) else {
        return div().flex_1().child(norsty_ui::waiting("no code")).into_any_element();
    };
    div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .child(tabs(p, &code, at, file, cx))
        .child(body(p, open, &code, at, file, cx))
        .child(talk::talk(p, open, &code, cx))
        .into_any_element()
}

/// Opens a file of the strategy at its first line.
fn show(p: &mut Page, file: usize) {
    p.lab.file = file;
    p.lab.whole = false;
    p.lab.numbers.close();
    p.lab.scroll.set_offset(Point::default());
}

/// The files of the strategy: its own, then those of the function agents it asks.
fn tabs(
    p: &Page,
    code: &StrategyCode,
    at: usize,
    file: &CodeFile,
    cx: &mut Context<Page>,
) -> AnyElement {
    let tabs = code.files.iter().enumerate().map(|(i, f)| {
        let on = i == at;
        let short = f.path.rsplit('/').next().unwrap_or(&f.path).to_owned();
        let of_function = f.path.contains("/functions/");
        div()
            .id(("file", i))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(6.))
            .border_r_1()
            .border_color(t::c(0.1))
            .cursor_pointer()
            .when(on, |d| d.bg(t::c(0.08)))
            .hover(|d| d.bg(t::c(0.05)))
            .child(icon(
                if of_function { Icon::Brain } else { Icon::Code },
                12.0,
                if of_function { t::rust() } else { t::mvp() },
            ))
            .child(num(short, 11.0, if on { t::text() } else { t::dim() }))
            .on_click(cx.listener(move |p, _, _, cx| {
                show(p, i);
                cx.notify();
            }))
    });
    let text = file.text.clone();
    let notes = p.h(cx).prefs.code_notes;
    div()
        .flex()
        .items_center()
        .border_b_1()
        .border_color(t::c(0.1))
        .children(tabs)
        .child(div().flex_1())
        .child(
            btn("code-notes", if notes { "Only code" } else { "Notes" })
                .small()
                .ghost()
                .icon(Icon::Eye)
                .tip(if notes {
                    "Hides the captions and the fields: the file as it is"
                } else {
                    "Shows the captions and the fields for the numbers"
                })
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.hub.update(cx, |h, _| {
                        h.prefs.code_notes = !notes;
                        h.prefs.save();
                    });
                    p.lab.numbers.close();
                    p.lab.scroll.set_offset(Point::default());
                    cx.notify();
                })),
        )
        .child(icon_btn("copy-code", Icon::Copy, t::dim()).mx(px(6.)).on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            crate::shell::toast(cx, "Copied", "the whole file", ToastKind::Info);
        }))
        .into_any_element()
}

/// The file with its colours; painted again when its text is another one.
fn painted(p: &mut Page, file: &CodeFile) -> Painted {
    if let Some((text, painted)) = &p.lab.painted
        && *text == file.text
    {
        return painted.clone();
    }
    let all: Vec<&str> = file.text.lines().collect();
    let (mut steps, mut rest) = (Vec::new(), Vec::new());
    for (i, block) in file.blocks.iter().enumerate() {
        for &(from, to) in &block.lines {
            let piece = lines(all.get(from - 1..to).unwrap_or_default());
            if folds(block.word) {
                rest.push((from, piece));
            } else {
                steps.push((i, from, piece));
            }
        }
    }
    rest.sort_by_key(|(from, _)| *from);
    let shift = steps.iter().map(|(_, _, lines)| shared_indent(lines)).min().unwrap_or(0);
    let painted = Painted::new(Shown { steps, rest, shift, file: lines(&all) });
    p.lab.painted = Some((file.text.clone(), painted.clone()));
    painted
}

/// What the code lies on.
fn sheet(p: &Page) -> gpui::Stateful<gpui::Div> {
    div()
        .id("code")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .track_scroll(&p.lab.scroll)
        .py(px(8.))
        .pr(px(10.))
}

fn body(
    p: &mut Page,
    open: &StrategyRow,
    code: &StrategyCode,
    at: usize,
    file: &CodeFile,
    cx: &mut Context<Page>,
) -> AnyElement {
    let own = at == 0;
    let shown = painted(p, file);
    if !p.h(cx).prefs.code_notes {
        return sheet(p).child(piece(&shown.file, 1, 0)).into_any_element();
    }
    let numbers = if own { numbers::rows(p, open, code, file, cx) } else { Vec::new() };
    let short = file.path.rsplit('/').next().unwrap_or(&file.path);
    let steps = shown.steps.iter().filter_map(|(i, from, lines)| {
        let block = file.blocks.get(*i)?;
        let ask =
            format!("In {short}, lines {from}–{} ({}): ", from + lines.len() - 1, block.title);
        Some(div().group("step").child(caption(*i, block, ask, cx)).child(piece(
            lines,
            *from,
            shown.shift,
        )))
    });
    let steps: Vec<_> = steps.collect();
    let folded: usize = shown.rest.iter().map(|(_, lines)| lines.len()).sum();
    let whole = p.lab.whole;
    let intent = file.blocks.iter().find(|block| block.word == StepWord::Intent);
    sheet(p)
        .children(intent.map(|block| idea(open, block, own)))
        .when(!numbers.is_empty(), |d| d.child(div().pb(px(4.)).children(numbers)))
        .children(steps)
        .child(
            div()
                .id("whole")
                .pl(px(gutter()))
                .pt(px(12.))
                .pb(px(4.))
                .cursor_pointer()
                .child(cap(
                    if whole {
                        "Hide the rest of the file".to_owned()
                    } else {
                        format!("The rest of the file · {folded} lines")
                    },
                    10.5,
                    t::dim(),
                ))
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.lab.whole = !whole;
                    cx.notify();
                })),
        )
        .when(whole, |d| {
            d.children(
                shown
                    .rest
                    .iter()
                    .map(|(from, lines)| div().pb(px(6.)).child(piece(lines, *from, 0))),
            )
        })
        .when(own, |d| d.child(ideas(code, cx)))
        .into_any_element()
}

/// What to try next: each starts a request to Claude.
fn ideas(code: &StrategyCode, cx: &mut Context<Page>) -> AnyElement {
    div()
        .opacity(0.6)
        .hover(|d| d.opacity(1.))
        .pl(px(gutter()))
        .pt(px(8.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .children(code.ideas.iter().enumerate().map(|(i, (title, ask))| {
            let ask = ask.clone();
            norsty_ui::chip(("idea", i), title.clone(), false, Some(t::mvp()))
                .on_click(cx.listener(move |p, _, w, cx| talk::prefill(p, &ask, w, cx)))
        }))
        .into_any_element()
}

/// A few words over the lines of a step; the rest of what there is to say waits under the
/// pointer, and so does the way to change it.
fn caption(i: usize, block: &CodeBlock, ask: String, cx: &mut Context<Page>) -> AnyElement {
    // The name of a function is in its line already.
    let named = !block.title.contains(' ');
    let title = if named { &block.text } else { &block.title };
    let text = block.text.clone();
    div()
        .flex()
        .items_center()
        .gap(px(7.))
        .pl(px(gutter()))
        .pt(px(9.))
        .pb(px(1.))
        .children(word(block.word).map(|(word, colour)| cap(word, 9.0, t::alpha(colour, 0.6))))
        .child(
            div()
                .id(("caption", i))
                .min_w(px(0.))
                .truncate()
                .child(t::body(title.clone(), 11.0, t::text_a(0.38)))
                .when(!text.is_empty(), |d| {
                    d.tooltip(move |w, cx| tooltip_view(text.clone().into(), w, cx))
                }),
        )
        .child(div().flex_1())
        .child(
            div()
                .id(("change", i))
                .flex_shrink_0()
                .invisible()
                .group_hover("step", |d| d.visible())
                .cursor_pointer()
                .child(cap("Change with Claude", 9.0, t::alpha(t::mvp(), 0.8)))
                .on_click(cx.listener(move |p, _, w, cx| talk::prefill(p, &ask, w, cx))),
        )
        .into_any_element()
}

/// What the file is for, and whom a strategy asks.
fn idea(open: &StrategyRow, block: &CodeBlock, own: bool) -> AnyElement {
    let asks = open.functions.iter().filter(|_| own).enumerate().map(|(i, f)| {
        let name = f.clone();
        norsty_ui::chip(("asks", i), format!("asks fn {f}"), false, Some(t::rust()))
            .on_click(move |_, w, cx| crate::shell::open_agent(cx, &name, w))
    });
    div()
        .pl(px(gutter()))
        .pb(px(6.))
        .flex()
        .items_start()
        .gap(px(10.))
        .child(div().flex_1().min_w(px(0.)).child(t::body(
            block.text.clone(),
            11.5,
            t::text_a(0.42),
        )))
        .child(div().flex().flex_shrink_0().gap(px(6.)).opacity(0.6).children(asks))
        .into_any_element()
}
