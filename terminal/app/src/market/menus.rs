//! Right-click menus of the watchlist: the lists switch (open, make, rename, delete) and a
//! row's menu (realtime or not, the company, another list, remove).

use gpui::{Context, Pixels, Point, SharedString, Window};
use norsty_ui::Icon;
use norsty_ui::overlay::{Entry, ToastKind};

use super::Market;
use crate::hub::hub;
use crate::shell::{self, toast};

impl Market {
    /// The lists: open one; make a new one; manage them; rename or delete the open one.
    pub(super) fn lists_menu(&mut self, at: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let h = self.hub(cx);
        let cur = h.list;
        let mut entries = vec![Entry::Header("WATCHLISTS".into())];
        for (i, l) in h.world.lists.iter().enumerate() {
            entries.push(
                Entry::item(SharedString::from(format!("open:{i}")), l.name.clone())
                    .icon(if l.auto { Icon::Filter } else { Icon::List })
                    .kbd(l.symbols.len().to_string())
                    .checked(i == cur),
            );
        }
        entries.push(Entry::Sep);
        entries.push(Entry::item("new", "New list").icon(Icon::Plus));
        entries.push(Entry::item("manage", "Manage the lists…").icon(Icon::Gear));
        let open = h.world.lists.get(cur).cloned();
        if let Some(l) = open.as_ref().filter(|l| !l.auto) {
            entries.push(Entry::item("rename", format!("Rename \"{}\"", l.name)));
            entries.push(Entry::item("delete", format!("Delete \"{}\"", l.name)).danger());
        }
        let name = open.map(|l| l.name).unwrap_or_default();
        shell::context_menu(cx, w, at, entries, 280.0, move |id, w, cx| {
            let hb = hub(cx);
            match id {
                "new" => {
                    shell::ask_text(cx, w, "New list", "", "", "Create", move |name, _, cx| {
                        hub(cx).update(cx, |h, cx| h.create_list(&name, Vec::new(), cx));
                    })
                }
                "manage" => shell::run_with(cx, "listsManager", w),
                "rename" => {
                    shell::ask_text(cx, w, "Rename the list", "", &name, "Save", move |n, _, cx| {
                        hub(cx).update(cx, |h, cx| h.rename_list(cur, &n, cx));
                    })
                }
                "delete" => {
                    if let Some(n) = hb.update(cx, |h, cx| h.delete_list(cur, cx)) {
                        toast(cx, "List deleted", &format!("\"{n}\""), ToastKind::Info);
                    }
                }
                o => {
                    if let Some(i) = o.strip_prefix("open:").and_then(|x| x.parse().ok()) {
                        hb.update(cx, |h, cx| h.set_list(i, cx));
                    }
                }
            }
        });
    }

    /// A row: on or off the stream, the company, another list, remove it.
    pub(super) fn row_menu(
        &mut self,
        s: &str,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let h = self.hub(cx);
        let cur = h.list;
        let Some(active) = h.world.lists.get(cur) else { return };
        let own = !active.auto;
        let on_top = active.symbols.iter().position(|x| x == s).is_some_and(|k| k < active.live);
        let others: Vec<(usize, String)> = h
            .world
            .lists
            .iter()
            .enumerate()
            .filter(|(i, l)| *i != cur && !l.auto && !l.symbols.iter().any(|x| x == s))
            .map(|(i, l)| (i, l.name.clone()))
            .collect();
        let mut entries = vec![Entry::Header(s.to_string().into())];
        if own {
            entries.push(if on_top {
                Entry::item("down", "Off the stream (lower part)").icon(Icon::ChevronDown)
            } else {
                Entry::item("up", "On the stream (realtime part)").icon(Icon::ChevronUp)
            });
        }
        entries.push(Entry::item("company", "About the company…").icon(Icon::Info));
        if !others.is_empty() {
            entries.push(Entry::Sep);
        }
        for (i, n) in &others {
            entries.push(Entry::item(
                SharedString::from(format!("to:{i}")),
                format!("Add to \"{n}\""),
            ));
        }
        if own {
            entries.push(Entry::Sep);
            entries
                .push(Entry::item("remove", format!("Remove from \"{}\"", active.name)).danger());
        }
        let s = s.to_string();
        shell::context_menu(cx, w, at, entries, 290.0, move |id, w, cx| {
            let hb = hub(cx);
            match id {
                "up" | "down" => {
                    let ok = hb.update(cx, |h, cx| h.move_realtime(&s, id == "up", cx));
                    if !ok && id == "up" {
                        toast(
                            cx,
                            "Realtime is full",
                            "30 symbols at most: move one down first",
                            ToastKind::Warn,
                        );
                    }
                }
                "company" => shell::open_company(cx, &s, w),
                "remove" => {
                    if let Some(n) = hb.update(cx, |h, cx| h.remove_from(&s, cur, cx)) {
                        toast(cx, "Removed", &format!("{s} from \"{n}\""), ToastKind::Info);
                    }
                }
                o => {
                    if let Some(i) = o.strip_prefix("to:").and_then(|x| x.parse().ok())
                        && let Some(n) = hb.update(cx, |h, cx| h.add_to(&s, i, cx))
                    {
                        toast(cx, "Added", &format!("{s} to \"{n}\""), ToastKind::Ok);
                    }
                }
            }
        });
    }
}
