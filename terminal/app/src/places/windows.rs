//! The notices window (`notifications_panel.dart`): every notice by kind, unread first.

use crate::data::NoteKind;
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use norsty_ui::theme::{self as t, cap, num};
use norsty_ui::{btn, segmented};

use super::page::{Page, scroll};

pub fn notices(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    // As `notifications_panel.dart`: a search over symbol, agent and text; chips by kind with
    // their counts and an Unread chip; each item with its actions (open the symbol, read);
    // Read all and Clear read.
    let kinds = ["All", "Approval", "Fill", "Risk", "Signal", "System", "Report", "Unread"];
    let k = p.sub;
    let search = p.input("note-q", "Search: symbol, agent, error…", "", cx);
    let q = p.text("note-q").trim().to_lowercase();
    let h = p.h(cx);
    let all = h.world.notes.clone();
    let unread = all.iter().filter(|n| !n.read).count();
    let count =
        |name: &str| all.iter().filter(|n| n.kind.label().eq_ignore_ascii_case(name)).count();
    let labels: Vec<String> = kinds
        .iter()
        .map(|x| match *x {
            "All" => format!("ALL · {}", all.len()),
            "Unread" => format!("UNREAD · {unread}"),
            other => format!("{} · {}", other.to_uppercase(), count(other)),
        })
        .collect();
    let label_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
    let notes: Vec<_> = all
        .into_iter()
        .filter(|n| match kinds[k] {
            "All" => true,
            "Unread" => !n.read,
            name => n.kind.label().eq_ignore_ascii_case(name),
        })
        .filter(|n| {
            q.is_empty()
                || n.title.to_lowercase().contains(&q)
                || n.body.to_lowercase().contains(&q)
                || n.symbol.as_ref().is_some_and(|s| s.to_lowercase().contains(&q))
        })
        .collect();
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(8.))
                .pt(px(8.))
                .child(cap(format!("{unread} UNREAD · {}", h.world.notes.len()), 10.0, t::acc_hi()))
                .child(div().flex_1())
                .child(btn("read-all", "Read all").small().on_click(cx.listener(|p, _, _, cx| {
                    p.hub.update(cx, |h, cx| {
                        h.world.mark_read();
                        cx.notify();
                    })
                })))
                .child(btn("clear-read", "Clear read").small().on_click(cx.listener(
                    |p, _, _, cx| {
                        p.hub.update(cx, |h, cx| {
                            h.world.notes.retain(|n| !n.read);
                            cx.notify();
                        })
                    },
                ))),
        )
        .child(div().px(px(8.)).pt(px(8.)).child(search))
        .child(div().flex().flex_wrap().items_center().gap(px(8.)).p(px(8.)).child(segmented(
            "note-kind",
            &label_refs,
            k,
            cx.listener(|p, i: &usize, _, cx| {
                p.sub = *i;
                cx.notify();
            }),
        )))
        .child(scroll(
            "notes",
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .when(notes.is_empty(), |d| d.child(t::body("Nothing here.", 11.5, t::dim())))
                .children(notes.into_iter().map(|n| {
                    let c = match n.kind {
                        NoteKind::Approval | NoteKind::Risk => t::alert(),
                        NoteKind::Fill => t::acc_hi(),
                        NoteKind::Signal | NoteKind::System | NoteKind::Report => t::acc(),
                    };
                    let sym = n.symbol.clone();
                    let id = n.id;
                    let read = n.read;
                    div()
                        .id(("note", n.id))
                        .p(px(8.))
                        .border_l_2()
                        .border_color(t::alpha(c, if n.read { 0.3 } else { 0.9 }))
                        .bg(if n.read { t::c(0.0) } else { t::c(0.06) })
                        .hover(|x| x.bg(t::c(0.08)))
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(cap(n.kind.label(), 9.0, c))
                                .child(div().flex_1())
                                .child(num(
                                    format!("{} · {}", t::day(n.t), t::hm(n.t)),
                                    9.0,
                                    t::faint(),
                                )),
                        )
                        .child(t::body(n.title.clone(), 12.5, t::text()))
                        .child(t::body(n.body, 11.0, t::dim()))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(6.))
                                .pt(px(4.))
                                .when_some(sym, |d, s| {
                                    let s2 = s.clone();
                                    d.child(
                                        btn(
                                            SharedString::from(format!("n-open-{id}")),
                                            format!("Open {s}"),
                                        )
                                        .small()
                                        .on_click(
                                            cx.listener(move |p, _, _, cx| {
                                                let s3 = s2.clone();
                                                p.hub.update(cx, |h, cx| {
                                                    if let Some(x) = h
                                                        .world
                                                        .notes
                                                        .iter_mut()
                                                        .find(|x| x.id == id)
                                                    {
                                                        x.read = true;
                                                    }
                                                    h.set_symbol(&s3, cx);
                                                    cx.notify();
                                                })
                                            }),
                                        ),
                                    )
                                })
                                .when(!read, |d| {
                                    d.child(
                                        btn(SharedString::from(format!("n-read-{id}")), "Read")
                                            .small()
                                            .on_click(cx.listener(move |p, _, _, cx| {
                                                p.hub.update(cx, |h, cx| {
                                                    if let Some(x) = h
                                                        .world
                                                        .notes
                                                        .iter_mut()
                                                        .find(|x| x.id == id)
                                                    {
                                                        x.read = true;
                                                    }
                                                    cx.notify();
                                                })
                                            })),
                                    )
                                }),
                        )
                })),
        ))
        .into_any_element()
}
