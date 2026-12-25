//! The watchlists manager: the lists, their realtime top (at most 30 on the stream) and the
//! rest; make, rename and delete a list; add, move and remove tickers.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};

use norsty_ui::theme::{self as t, cap, num};
use norsty_ui::{Icon, btn, chip};

use super::page::Page;
use crate::hub::MAX_REALTIME;
use crate::shell;
use norsty_ui::overlay::ToastKind;

pub fn lists_manager(p: &mut Page, _w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let name_in = p.input("list-name", "new list name", "", cx);
    let cur0 = p.h(cx).list;
    let add: super::pick::OnPick =
        std::rc::Rc::new(move |p: &mut Page, s: String, cx: &mut Context<Page>| {
            p.hub.update(cx, |h, cx| {
                h.add_to(&s, cur0, cx);
            });
        });
    let add_in = super::pick::ticker_search(
        p,
        "list-add",
        "list-add-q",
        "list-add-asked",
        "add a ticker: search",
        add,
        cx,
    );
    let h = p.h(cx);
    let lists = h.world.lists.clone();
    let cur = h.list;
    let list = lists.get(cur).cloned();
    let new_name = p.text("list-name");
    let own = list.as_ref().is_some_and(|l| !l.auto);
    let (live, rest): (Vec<String>, Vec<String>) =
        list.as_ref().map_or((Vec::new(), Vec::new()), |l| {
            let n = l.live.min(l.symbols.len());
            (l.symbols[..n].to_vec(), l.symbols[n..].to_vec())
        });
    let row = |s: String, top: bool, i: usize, cx: &mut Context<Page>| {
        let (s1, s2) = (s.clone(), s.clone());
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(6.))
            .py(px(2.))
            .hover(|d| d.bg(t::c(0.05)))
            .child(num(s, 12.5, t::text()))
            .child(div().flex_1())
            .when(own, |d| {
                d.child(
                    norsty_ui::icon_btn(
                        ("lm-mv", i + if top { 0 } else { 1000 }),
                        if top { Icon::ChevronDown } else { Icon::ChevronUp },
                        t::acc_hi(),
                    )
                    .on_click(cx.listener(move |p, _, _, cx| {
                        let ok = p.hub.update(cx, |h, cx| h.move_realtime(&s1, !top, cx));
                        if !ok && !top {
                            shell::toast(
                                cx,
                                "Realtime is full",
                                "30 symbols at most",
                                ToastKind::Warn,
                            );
                        }
                    })),
                )
                .child(
                    norsty_ui::icon_btn(
                        ("lm-x", i + if top { 0 } else { 1000 }),
                        Icon::Close,
                        t::faint(),
                    )
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.hub.update(cx, |h, cx| {
                            h.remove_from(&s2, cur, cx);
                        });
                    })),
                )
            })
    };
    let live_rows: Vec<_> =
        live.into_iter().enumerate().map(|(i, s)| row(s, true, i, cx).into_any_element()).collect();
    let rest_rows: Vec<_> = rest
        .into_iter()
        .enumerate()
        .map(|(i, s)| row(s, false, i, cx).into_any_element())
        .collect();
    let (nl, nr) = (live_rows.len(), rest_rows.len());
    div()
        .size_full()
        .flex()
        .child(
            div()
                .w(px(260.))
                .border_r_1()
                .border_color(t::c(0.1))
                .p(px(10.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .children(lists.iter().enumerate().map(|(i, l)| {
                    chip(
                        ("lm", i),
                        format!("{}{}", l.name, if l.auto { " · auto" } else { "" }),
                        i == cur,
                        None,
                    )
                    .on_click(
                        cx.listener(move |p, _, _, cx| p.hub.update(cx, |h, cx| h.set_list(i, cx))),
                    )
                }))
                .child(div().pt(px(10.)).child(name_in))
                .child(
                    btn("lm-new", "New list")
                        .small()
                        .disabled(new_name.trim().is_empty())
                        .on_click(cx.listener(move |p, _, _, cx| {
                            let n = new_name.trim().to_string();
                            p.hub.update(cx, |h, cx| h.create_list(&n, Vec::new(), cx));
                            if let Some(i) = p.inputs.get("list-name") {
                                i.update(cx, |i, cx| i.set_text("", cx));
                            }
                        })),
                )
                .when(own, |d| {
                    d.child(btn("lm-del", "Delete this list").small().danger().on_click(
                        cx.listener(move |p, _, _, cx| {
                            p.hub.update(cx, |h, cx| {
                                h.delete_list(cur, cx);
                            });
                        }),
                    ))
                }),
        )
        .child(
            div()
                .id("lm-body")
                .flex_1()
                .p(px(10.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .overflow_y_scroll()
                .when(own, |d| {
                    d.child(div().flex().gap(px(6.)).child(div().w(px(260.)).child(add_in)).child(
                        cap("only tickers that exist · ↩ takes the first hit", 9.0, t::faint()),
                    ))
                })
                .when(!own, |d| {
                    d.child(t::body(
                        list.as_ref()
                            .map_or(String::new(), |l| format!("Filled by the feed: {}", l.rule)),
                        11.0,
                        t::faint(),
                    ))
                })
                .child(div().pt(px(6.)).child(cap(
                    format!("REALTIME · {nl}/{MAX_REALTIME}"),
                    10.0,
                    t::acc_hi(),
                )))
                .children(live_rows)
                .child(div().pt(px(8.)).child(cap(
                    format!("NOT REALTIME · {nr} · updated when opened"),
                    10.0,
                    t::dim(),
                )))
                .children(rest_rows),
        )
        .into_any_element()
}
