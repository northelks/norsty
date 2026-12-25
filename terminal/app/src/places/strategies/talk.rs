//! The terminal under the code: a talk with Claude about this strategy, what it changed line
//! by line, and Build, which makes the change run. A built-in strategy is copied first.

use std::path::PathBuf;

use gpui::{AnyElement, Context, Focusable, Hsla, Window, div, prelude::*, px};
use norsty_proto::methods::{StrategiesCode, StrategiesList};
use norsty_proto::params::{Named, Nothing};
use norsty_proto::strategies::{Origin, StrategyCode, StrategyRow};
use norsty_ui::code::FACE;
use norsty_ui::theme::{self as t, cap, num};
use norsty_ui::{Icon, btn, icon};

use super::super::page::Page;
use super::key;
use crate::claude::{About, Job, Line, Said, Talk};

/// Puts `words` into the field of the talk, the cursor behind them.
pub(super) fn prefill(p: &mut Page, words: &str, w: &mut Window, cx: &mut Context<Page>) {
    let field = p.input("talk", "", "", cx);
    field.update(cx, |field, cx| field.set_text(words.to_owned(), cx));
    w.focus(&field.focus_handle(cx), cx);
    cx.notify();
}

/// Takes in what the talk of `strategy` said since the last frame.
pub(super) fn look(p: &mut Page, strategy: &str, cx: &mut Context<Page>) {
    let ended =
        p.lab.talks.entry(strategy.to_owned()).or_insert_with(|| Talk::open(strategy)).look();
    let Some(job) = ended else { return };
    // The files may be others now; after a build the settings and the tests too.
    p.fetch::<StrategiesCode>(key("code", strategy), &Named { name: strategy.to_owned() }, cx);
    if job == Job::Build {
        p.fetch::<StrategiesList>("strategies", &Nothing {}, cx);
    }
}

fn line(said: &Line) -> AnyElement {
    let (mark, colour, back): (&str, Hsla, Option<Hsla>) = match said.said {
        Said::You => ("❯", t::acc_hi(), None),
        Said::Claude => (" ", t::text_a(0.86), None),
        Said::Tool => ("·", t::rust(), None),
        Said::Removed => ("−", t::down_c(), Some(t::alpha(t::down_c(), 0.08))),
        Said::Added => ("+", t::up_c(), Some(t::alpha(t::up_c(), 0.08))),
        Said::Note => ("·", t::mvp(), None),
        Said::Trouble => ("!", t::down_c(), None),
    };
    div()
        .flex()
        .gap(px(8.))
        .when(said.said == Said::You, |d| d.pt(px(8.)))
        .when_some(back, |d, c| d.bg(c))
        .child(div().w(px(12.)).flex_shrink_0().text_color(colour).child(mark))
        .child(div().flex_1().min_w(px(0.)).text_color(colour).child(said.text.clone()))
        .into_any_element()
}

/// The terminal.
pub(super) fn talk(
    p: &mut Page,
    open: &StrategyRow,
    code: &StrategyCode,
    cx: &mut Context<Page>,
) -> AnyElement {
    let source = code.source.as_ref().map(PathBuf::from);
    let field = p.input("talk", "Ask about this code, or say what to change…", "", cx);
    field.update(cx, |field, _| {
        field.bare = true;
        field.face = Some(FACE.into());
        field.block_cursor = true;
    });
    if p.flag("submitted") && p.text("submitted_by") == "talk" {
        p.flags.remove("submitted");
        let words = p.text("talk");
        if let Some(talk) = p.lab.talks.get_mut(&open.name)
            && talk.job().is_none()
            && !words.trim().is_empty()
        {
            let about = source.as_deref().map_or(About::BuiltIn(&code.files), About::Own);
            talk.ask(&open.name, &words, about);
            field.update(cx, |field, cx| field.clear(cx));
        }
    }
    let tall = p.flag("talk-tall");
    let Some(talk) = p.lab.talks.get(&open.name) else {
        return div().into_any_element();
    };
    let (job, changed, errors) = (talk.job(), talk.changed(), talk.errors());
    let lines: Vec<AnyElement> = talk.lines().iter().map(line).collect();
    if p.lab.heard != lines.len() {
        p.lab.heard = lines.len();
        p.lab.talk_scroll.scroll_to_bottom();
    }
    let spent = talk.usd();
    let bar = bar(open, code.ahead, job, changed, errors, spent, tall, cx);
    let hint = if source.is_some() {
        "This talk is about this strategy only and is kept between launches. Claude reads and edits \
the folder of your strategies; it cannot run commands, reach your keys or send an order."
    } else {
        "This one came with Norsty and stays as it is. Ask Claude about it here. Make a copy to have \
one of your own that you and Claude can change."
    };
    div()
        // Nothing said yet: the code takes the room.
        .h(px(match (tall, lines.is_empty()) {
            (true, _) => 560.,
            (false, true) => 128.,
            (false, false) => 196.,
        }))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(t::c(0.16))
        .bg(t::bg1())
        .child(bar)
        .child(
            div()
                .id("talk-lines")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .track_scroll(&p.lab.talk_scroll)
                .px(px(14.))
                .py(px(6.))
                .font_family(FACE)
                .text_size(px(norsty_ui::code::SIZE * t::scale()))
                .line_height(px(norsty_ui::code::SIZE * t::scale() * 1.5))
                .when(lines.is_empty(), |d| d.child(t::body(hint, 11.0, t::text_a(0.6))))
                .children(lines)
                .when(job == Some(Job::Claude), |d| {
                    d.child(div().text_color(t::mvp()).child("· thinking…"))
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(14.))
                .py(px(8.))
                .border_t_1()
                .border_color(t::c(0.1))
                .child(div().font_family(FACE).text_color(t::mvp()).child("❯"))
                .child(div().flex_1().min_w(px(0.)).child(field)),
        )
        .into_any_element()
}

/// A button's work on the talk of `strategy`; the code is read anew after it.
fn act(
    strategy: &str,
    work: fn(&mut Talk),
    cx: &Context<Page>,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static + use<> {
    let (name, page) = (strategy.to_owned(), cx.entity());
    move |_, _, cx| {
        page.update(cx, |p, cx| {
            if let Some(talk) = p.lab.talks.get_mut(&name) {
                work(talk);
            }
            p.fetch::<StrategiesCode>(key("code", &name), &Named { name: name.clone() }, cx);
            cx.notify();
        });
    }
}

#[expect(clippy::too_many_arguments, reason = "the parts of one bar, used once")]
fn bar(
    open: &StrategyRow,
    ahead: bool,
    job: Option<Job>,
    changed: bool,
    errors: Option<String>,
    spent: f64,
    tall: bool,
    cx: &mut Context<Page>,
) -> AnyElement {
    let (stop, undo, clear) = (
        act(&open.name, Talk::stop, cx),
        act(&open.name, Talk::undo, cx),
        act(&open.name, Talk::clear, cx),
    );
    let own = open.origin != Origin::BuiltIn;
    let copy = (!own).then(|| {
        let from = open.name.clone();
        btn("copy-strategy", "Make a copy")
            .small()
            .color(t::mvp())
            .tip("A strategy of your own that starts from this code, in your folder")
            .on_click(cx.listener(move |p, _, _, cx| super::make(p, Some(&from), cx)))
    });
    let build = own.then(|| {
        let name = open.name.clone();
        btn("build", if job == Some(Job::Build) { "Building…" } else { "Build" })
            .small()
            .active(ahead)
            .color(t::mvp())
            .disabled(job.is_some())
            .tip("Compiles your strategies; the Terminal and norsty then run them")
            .on_click(cx.listener(move |p, _, _, cx| {
                if let Some(talk) = p.lab.talks.get_mut(&name) {
                    talk.build();
                }
                cx.notify();
            }))
    });
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(14.))
        .py(px(5.))
        .border_b_1()
        .border_color(t::c(0.08))
        .child(icon(Icon::Terminal, 13.0, t::mvp()))
        .child(cap(format!("CLAUDE · {}", open.name), 10.0, t::text()))
        .when(spent > 0.0, |d| d.child(num(format!("${spent:.2}"), 9.5, t::faint())))
        .when(ahead, |d| d.child(cap("changed since the last build", 9.5, t::mvp())))
        .child(div().flex_1())
        .children(errors.map(|errors| {
            btn("fix", "Let Claude fix it").small().on_click(cx.listener(move |p, _, w, cx| {
                prefill(p, &format!("It does not build. Fix it: {errors}"), w, cx);
            }))
        }))
        .when(changed, |d| {
            d.child(
                btn("undo-claude", "Undo the last change")
                    .small()
                    .tip("Puts this strategy's files back as they were before the last answer")
                    .on_click(undo),
            )
        })
        .children(copy)
        .children(build)
        .when(job.is_some(), |d| d.child(btn("stop-talk", "Stop").small().danger().on_click(stop)))
        .when(job.is_none(), |d| {
            d.child(
                btn("new-talk", "New talk")
                    .small()
                    .tip("Forgets this talk; the code stays")
                    .on_click(clear),
            )
        })
        .child(btn("tall-talk", if tall { "Lower" } else { "Taller" }).small().on_click(
            cx.listener(move |p, _, _, cx| {
                p.flags.insert("talk-tall", !tall);
                cx.notify();
            }),
        ))
        .into_any_element()
}
