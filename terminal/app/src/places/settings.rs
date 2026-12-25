//! Settings: Alpaca (the login: the paper account's key pair, kept in `~/.norsty/keys.env`),
//! General, Data, Hotkeys (record a key, conflicts lit), Notifications. Calm register; every
//! change is saved at once.

use gpui::{
    AnyElement, Context, FocusHandle, KeyDownEvent, SharedString, Window, div, prelude::*, px,
};
use norsty_ui::theme::{self as t, FontScale, Reg, cap, num};
use norsty_ui::{btn, fact, field_row, heading, section, segmented, toggle};

use super::page::{Page, page_tabs, scroll};
use crate::cmds::{self, CMDS, key_label};
use crate::prefs::Prefs;

fn set(p: &mut Page, cx: &mut Context<Page>, f: impl FnOnce(&mut Prefs)) {
    p.hub.update(cx, |h, cx| {
        f(&mut h.prefs);
        h.prefs_changed(cx);
        crate::hub::apply_motion(&h.prefs, cx);
    });
}

/// Stores one key in `~/.norsty/keys.env` through `keys.set` (the value goes in a message on the
/// server's stdin, never on a command line).
fn store_key(name: &str, value: &str) -> Result<(), String> {
    let key = norsty_proto::params::Key { name: name.to_owned(), value: value.to_owned() };
    crate::feed::call::<norsty_proto::methods::KeysSet>(&key)
        .recv_timeout(std::time::Duration::from_secs(30))
        .map_err(|e| e.to_string())??;
    // The server reads the keys when it starts.
    crate::feed::restart_server();
    Ok(())
}

/// Settings → Alpaca: the paper account's key pair (Alpaca → Paper → API keys).
fn alpaca(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let r = Reg::Calm;
    let id_in = p.input("apca-id", "Key ID (PK…)", "", cx);
    let secret_in = p.input("apca-secret", "Secret key", "", cx);
    if let Some(i) = p.inputs.get("apca-secret") {
        i.update(cx, |i, _| i.secret = true);
    }
    let (id, secret) =
        (p.text("apca-id").trim().to_string(), p.text("apca-secret").trim().to_string());
    let a = p.h(cx).alpaca.clone();
    let status = match &a {
        None => "checking…".into(),
        Some(Err(error)) => format!("cannot ask Alpaca: {error}"),
        Some(Ok(s)) if s.ok => {
            let account = s.account.as_ref();
            format!(
                "logged in · paper account {} · {}",
                account.map_or("", |x| &x.account),
                account.map_or("", |x| &x.status)
            )
        }
        Some(Ok(s)) if s.keys => {
            format!("keys set, but Alpaca says: {}", s.error.as_deref().unwrap_or("no answer"))
        }
        Some(Ok(_)) => "not logged in".into(),
    };
    let ok = matches!(&a, Some(Ok(s)) if s.ok);
    let known = a.as_ref().and_then(|a| a.as_ref().ok());
    let found: Vec<String> = known
        .iter()
        .flat_map(|s| &s.sources)
        .map(|key| format!("{} · {}", key.name, key.from))
        .collect();
    let account = known.and_then(|s| s.account.as_ref());
    let w = &p.h(cx).world;
    let grey = t::text_a(0.8);
    let facts = div()
        .child(section("What comes over it"))
        .child(fact("Keys from", found.join("   "), grey))
        .children(w.acct.as_ref().map(|a| {
            let (equity, power) = (t::money(a.equity, false), t::money(a.buying_power, false));
            fact("Equity", format!("{equity} · buying power {power}"), grey)
        }))
        .children(account.map(|a| fact("Market data", a.feed.to_uppercase(), grey)))
        .child(fact("Stream", format!("{} {}", w.stream.0, w.stream.1), grey))
        .child(fact(
            "On the stream",
            format!("{} of 30 · {}", w.realtime.len(), w.realtime.join(" ")),
            grey,
        ))
        .children(account.map(|a| fact("Store", a.data.clone(), grey)));
    div()
        .flex()
        .flex_col()
        .child(heading("Alpaca · paper account"))
        .child(field_row("State", None, num(status, 12.0, if ok { t::up_c() } else { t::alert() }), r))
        .child(field_row("Key ID", Some("Alpaca → Paper Trading → API keys".into()), div().w(px(320.)).child(id_in), r))
        .child(field_row("Secret", Some("kept in ~/.norsty/keys.env, readable by you only".into()), div().w(px(320.)).child(secret_in), r))
        .child(div().flex().gap(px(8.)).pt(px(8.)).child(btn("apca-save", "Log in").primary().disabled(id.is_empty() || secret.is_empty()).on_click(cx.listener(move |p, _, _, cx| {
            let r = store_key("APCA_API_KEY_ID", &id).and_then(|()| store_key("APCA_API_SECRET_KEY", &secret));
            match r {
                Ok(()) => {
                    for k in ["apca-id", "apca-secret"] {
                        if let Some(i) = p.inputs.get(k) {
                            i.update(cx, |i, cx| i.set_text("", cx));
                        }
                    }
                    crate::shell::toast(cx, "Alpaca", "keys stored; Norsty starts again on your data", norsty_ui::overlay::ToastKind::Ok);
                    p.hub.update(cx, |h, cx| h.use_own_alpaca(true, cx));
                }
                Err(e) => crate::shell::toast(cx, "Alpaca: keys not stored", &e, norsty_ui::overlay::ToastKind::Important),
            }
        }))).child(btn("apca-check", "Check again").small().on_click(cx.listener(|p, _, _, cx| p.hub.update(cx, |h, _| h.relogin())))))
        .child(facts)
        .child(div().pt(px(12.)).child(t::body(
            "One login for everything: market data (IEX live, SIP history) and the paper account. Orders go there only from the strategies you start; the Terminal never sends one by itself. Keys in the environment or the repository's .env (APCA_API_KEY_ID, APCA_API_SECRET_KEY) win over these.",
            11.0,
            t::faint(),
        )))
        .into_any_element()
}

pub fn settings(p: &mut Page, w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let tabs = page_tabs(p, &["Alpaca", "General", "Data", "Hotkeys", "Notifications"], cx);
    let pr = p.h(cx).prefs.clone();
    let r = Reg::Calm;
    let body: AnyElement = match p.tab {
        0 => alpaca(p, cx),
        1 => {
            let fs = FontScale::ALL.iter().position(|f| f.label() == pr.font_scale).unwrap_or(1);
            let mo = norsty_ui::motion::Motion::ALL
                .iter()
                .position(|m| m.key() == pr.motion)
                .unwrap_or(0);
            let oq = ["ask", "hide", "quit"].iter().position(|x| *x == pr.on_quit).unwrap_or(0);
            div()
                .flex()
                .flex_col()
                .child(heading("Look"))
                .child(field_row(
                    "Font size",
                    None,
                    segmented(
                        "fs",
                        &["Small", "Normal", "Large", "Larger"],
                        fs,
                        cx.listener(|p, i: &usize, _, cx| {
                            set(p, cx, |pr| pr.font_scale = FontScale::ALL[*i].label().into())
                        }),
                    ),
                    r,
                ))
                .child(field_row(
                    "Motion",
                    Some("macOS Reduce Motion picks Calm".into()),
                    segmented(
                        "motion",
                        &["Full", "Calm", "Off"],
                        mo,
                        cx.listener(|p, i: &usize, _, cx| {
                            set(p, cx, |pr| {
                                pr.motion = norsty_ui::motion::Motion::ALL[*i].key().into()
                            })
                        }),
                    ),
                    r,
                ))
                .child(field_row(
                    "Dense mode",
                    Some("rows a quarter lower".into()),
                    toggle(
                        "dense",
                        pr.dense,
                        cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.dense = *v)),
                    ),
                    r,
                ))
                .child(field_row(
                    "Colour-blind palette",
                    Some("blue up, orange down".into()),
                    toggle(
                        "cb",
                        pr.colorblind,
                        cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.colorblind = *v)),
                    ),
                    r,
                ))
                .child(heading("Charts"))
                .child(field_row(
                    "Extended hours",
                    Some("the chart's own switch changes it live".into()),
                    toggle(
                        "ext",
                        pr.ext,
                        cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.ext = *v)),
                    ),
                    r,
                ))
                .child(field_row(
                    "Frame times in the status line",
                    None,
                    toggle(
                        "ft",
                        pr.frame_times,
                        cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.frame_times = *v)),
                    ),
                    r,
                ))
                .child(heading("Quit"))
                .child(field_row(
                    "⌘Q",
                    None,
                    segmented(
                        "quit",
                        &["Ask", "Hide in the menu bar", "Quit"],
                        oq,
                        cx.listener(|p, i: &usize, _, cx| {
                            set(p, cx, |pr| pr.on_quit = ["ask", "hide", "quit"][*i].into())
                        }),
                    ),
                    r,
                ))
                .into_any_element()
        }
        2 => super::data::data(p, cx),
        3 => hotkeys(p, w, cx, &pr),
        _ => div()
            .flex()
            .flex_col()
            .child(heading("Notifications"))
            .child(field_row(
                "macOS notifications",
                Some("orders made and filled, positions opened and closed".into()),
                toggle(
                    "osn",
                    pr.os_notifications,
                    cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.os_notifications = *v)),
                ),
                r,
            ))
            .child(field_row(
                "Sounds",
                None,
                toggle(
                    "snd",
                    pr.sounds,
                    cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.sounds = *v)),
                ),
                r,
            ))
            .into_any_element(),
    };
    // Data scrolls by itself.
    let body = if p.tab == 2 { body } else { scroll("settings-body", body) };
    div().size_full().flex().flex_col().child(tabs).child(body).into_any_element()
}

/// Settings → Hotkeys: every command with its key; Record listens for the next chord.
fn hotkeys(p: &mut Page, w: &mut Window, cx: &mut Context<Page>, pr: &Prefs) -> AnyElement {
    let recording = p.strs.get("rec").cloned();
    let conflicts = cmds::conflicts(&pr.hotkeys);
    let focus: FocusHandle = p.focus_for_record(cx);
    if recording.is_some() {
        w.focus(&focus, cx);
    }
    let filter_in = p.input("hk-filter", "filter commands…", "", cx);
    let filter = p.text("hk-filter").to_lowercase();
    div()
        .track_focus(&focus)
        .on_key_down(cx.listener(|p, e: &KeyDownEvent, _, cx| {
            let Some(id) = p.strs.get("rec").cloned() else { return };
            let k = &e.keystroke;
            if ["shift", "control", "alt", "platform", "function"].contains(&k.key.as_str()) {
                return;
            }
            let mut s = String::new();
            if k.modifiers.control {
                s.push_str("ctrl-");
            }
            if k.modifiers.alt {
                s.push_str("alt-");
            }
            if k.modifiers.shift {
                s.push_str("shift-");
            }
            if k.modifiers.platform {
                s.push_str("cmd-");
            }
            s.push_str(&k.key);
            p.strs.remove("rec");
            if k.key != "escape" {
                set(p, cx, |pr| {
                    pr.hotkeys.insert(id.clone(), s.clone());
                });
                crate::shell::toast(
                    cx,
                    "Key saved",
                    &format!("{} → {} (restart to bind)", id, key_label(&s)),
                    norsty_ui::overlay::ToastKind::Ok,
                );
            }
            cx.stop_propagation();
            cx.notify();
        }))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().flex().gap(px(8.)).pb(px(6.)).child(div().w(px(300.)).child(filter_in)).child(
            num(
                format!("{} conflicts", conflicts.len()),
                10.0,
                if conflicts.is_empty() { t::faint() } else { t::alert() },
            ),
        ))
        .children(
            CMDS.iter()
                .filter(|c| {
                    filter.is_empty()
                        || c.label.to_lowercase().contains(&filter)
                        || c.cli.contains(&filter)
                })
                .map(|c| {
                    let key = pr.hotkeys.get(c.id).cloned().unwrap_or_else(|| c.key.to_string());
                    let custom = pr.hotkeys.contains_key(c.id);
                    let clash = conflicts.iter().any(|(a, b, _)| *a == c.id || *b == c.id);
                    let rec = recording.as_deref() == Some(c.id);
                    let id = c.id;
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .py(px(2.))
                        .border_b_1()
                        .border_color(t::c(0.05))
                        .child(div().w(px(80.)).child(cap(c.group.to_uppercase(), 8.5, t::faint())))
                        .child(div().flex_1().child(t::body(
                            c.label.replace("{symbol}", "symbol"),
                            11.5,
                            t::text_a(0.85),
                        )))
                        .child(div().w(px(110.)).child(num(
                            if rec {
                                "press a key…".into()
                            } else if key.is_empty() {
                                "—".into()
                            } else {
                                key_label(&key)
                            },
                            11.0,
                            if clash {
                                t::alert()
                            } else if custom {
                                t::acc_hi()
                            } else {
                                t::dim()
                            },
                        )))
                        .child(
                            btn(
                                SharedString::from(format!("rec-{id}")),
                                if rec { "…" } else { "Record" },
                            )
                            .small()
                            .on_click(cx.listener(
                                move |p, _, _, cx| {
                                    p.strs.insert("rec", id.to_string());
                                    cx.notify();
                                },
                            )),
                        )
                        .when(custom, |d| {
                            d.child(
                                btn(SharedString::from(format!("reset-{id}")), "Default")
                                    .small()
                                    .ghost()
                                    .on_click(cx.listener(move |p, _, _, cx| {
                                        set(p, cx, |pr| {
                                            pr.hotkeys.remove(id);
                                        })
                                    })),
                            )
                        })
                }),
        )
        .into_any_element()
}

impl Page {
    fn focus_for_record(&mut self, cx: &mut Context<Self>) -> FocusHandle {
        if self.strs.contains_key("__focus") {
            if let Some(f) = self.focus_slot.clone() {
                return f;
            }
        }
        let f = cx.focus_handle();
        self.focus_slot = Some(f.clone());
        self.strs.insert("__focus", String::new());
        f
    }
}
