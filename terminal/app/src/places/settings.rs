//! Settings: Alpaca (the login: the paper account's key pair, kept in the macOS Keychain),
//! General, Charts, Hotkeys (record a key, conflicts lit), Notifications, Privacy. Calm
//! register; every change is saved at once.

use gpui::{
    AnyElement, Context, FocusHandle, KeyDownEvent, SharedString, Window, div, prelude::*, px,
};
use nt_kit::theme::{self as t, FontScale, Reg, cap, num};
use nt_kit::{btn, field_row, heading, segmented, slider, toggle};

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

/// Stores one key in the Keychain through `norsty keys set` (the value goes on stdin, never
/// on a command line).
fn store_key(name: &str, value: &str) -> Result<(), String> {
    use std::io::Write as _;
    let mut child = crate::hub::norsty(crate::hub::Store::Market)
        .args(["keys", "set", name])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut i) = child.stdin.take() {
        writeln!(i, "{value}").map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("failed").to_string())
    }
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
    let a = p.h(cx).alpaca.clone().unwrap_or(serde_json::Value::Null);
    let status = if a["ok"] == true {
        format!(
            "logged in · paper account {} · {}",
            a["account"].as_str().unwrap_or(""),
            a["status"].as_str().unwrap_or("")
        )
    } else if a["keys"] == true {
        format!("keys set, but Alpaca says: {}", a["error"].as_str().unwrap_or("no answer"))
    } else if a.is_null() {
        "checking…".into()
    } else {
        "not logged in".into()
    };
    let ok = a["ok"] == true;
    div()
        .flex()
        .flex_col()
        .child(heading("Alpaca · paper account"))
        .child(field_row("State", None, num(status, 12.0, if ok { t::up_c() } else { t::alert() }), r))
        .child(field_row("Key ID", Some("Alpaca → Paper Trading → API keys".into()), div().w(px(320.)).child(id_in), r))
        .child(field_row("Secret", Some("kept in the macOS Keychain (org.norsty), never in a file here".into()), div().w(px(320.)).child(secret_in), r))
        .child(div().flex().gap(px(8.)).pt(px(8.)).child(btn("apca-save", "Log in").primary().disabled(id.is_empty() || secret.is_empty()).on_click(cx.listener(move |p, _, _, cx| {
            let r = store_key("APCA_API_KEY_ID", &id).and_then(|()| store_key("APCA_API_SECRET_KEY", &secret));
            match r {
                Ok(()) => {
                    for k in ["apca-id", "apca-secret"] {
                        if let Some(i) = p.inputs.get(k) {
                            i.update(cx, |i, cx| i.set_text("", cx));
                        }
                    }
                    crate::shell::toast(cx, "Alpaca", "keys stored; Norsty starts again on your data", nt_kit::overlay::ToastKind::Ok);
                    p.hub.update(cx, |h, cx| h.use_own_alpaca(true, cx));
                }
                Err(e) => crate::shell::toast(cx, "Alpaca: keys not stored", &e, nt_kit::overlay::ToastKind::Important),
            }
        }))).child(btn("apca-check", "Check again").small().on_click(cx.listener(|p, _, _, cx| p.hub.update(cx, |h, _| h.relogin())))))
        .child(div().pt(px(12.)).child(t::body(
            "One login for everything: market data (IEX live, SIP history) and the paper account. Orders go there only from the strategies you start; the Terminal never sends one by itself. Keys in .env (APCA_API_KEY_ID, APCA_API_SECRET_KEY) work too.",
            11.0,
            t::faint(),
        )))
        .into_any_element()
}

pub fn settings(p: &mut Page, w: &mut Window, cx: &mut Context<Page>) -> AnyElement {
    let tabs = page_tabs(
        p,
        &["Alpaca", "General", "Data", "Charts", "Hotkeys", "Notifications", "Privacy"],
        cx,
    );
    // Data has its own side list and scroll (moved here from its section, 2026-12-01).
    if p.tab == 2 {
        let body = super::data::data(p, w, cx);
        return div()
            .size_full()
            .flex()
            .flex_col()
            .child(tabs)
            .child(div().flex_1().min_h(px(0.)).child(body))
            .into_any_element();
    }
    let pr = p.h(cx).prefs.clone();
    let r = Reg::Calm;
    let body: AnyElement = match p.tab {
        0 => alpaca(p, cx),
        1 => {
            let fs = FontScale::ALL.iter().position(|f| f.label() == pr.font_scale).unwrap_or(1);
            let mo = nt_motion::Motion::ALL.iter().position(|m| m.key() == pr.motion).unwrap_or(0);
            let places = ["research", "agents"];
            let sp = places
                .iter()
                .position(|x| *x == pr.start_place)
                .unwrap_or(usize::from(matches!(pr.start_place.as_str(), "lab")));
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
                            set(p, cx, |pr| pr.motion = nt_motion::Motion::ALL[*i].key().into())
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
                .child(heading("Numbers and time"))
                .child(field_row(
                    "24-hour clock",
                    None,
                    toggle(
                        "clock",
                        pr.clock_24h,
                        cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.clock_24h = *v)),
                    ),
                    r,
                ))
                .child(field_row(
                    "Thin space between thousands",
                    None,
                    toggle(
                        "thin",
                        pr.thin_space,
                        cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.thin_space = *v)),
                    ),
                    r,
                ))
                .child(heading("Editor"))
                .child(field_row(
                    "Edit opens",
                    Some("the Edit buttons and menus open files here".into()),
                    {
                        use nt_kit::editor::Editor;
                        let at = Editor::ALL
                            .iter()
                            .position(|e| *e == Editor::parse(&pr.editor))
                            .unwrap_or(0);
                        segmented(
                            "editor",
                            &Editor::ALL.map(Editor::label),
                            at,
                            cx.listener(|p, i: &usize, _, cx| {
                                set(p, cx, |pr| pr.editor = Editor::ALL[*i].key().into())
                            }),
                        )
                    },
                    r,
                ))
                .child(heading("Start and quit"))
                .child(field_row(
                    "Open at start",
                    Some("the section the window opens on".into()),
                    segmented(
                        "start",
                        &["Research", "Agents"],
                        sp.min(1),
                        cx.listener(move |p, i: &usize, _, cx| {
                            set(p, cx, |pr| {
                                pr.start_place = places[*i].into();
                                pr.section = places[*i].into();
                            })
                        }),
                    ),
                    r,
                ))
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
        3 => {
            let methods = ["close", "hl", "lh", "ohlc"];
            let mi = methods.iter().position(|m| *m == pr.pnf_method).unwrap_or(1);
            div()
                .flex()
                .flex_col()
                .child(heading("Point & figure"))
                .child(field_row("Box", Some(format!("{} {}", pr.pnf_box, if pr.pnf_points { "points" } else { "%" }).into()), slider("box", pr.pnf_box, 0.25, 5.0, 0.25, cx.listener(|p, v: &f64, _, cx| set(p, cx, |pr| pr.pnf_box = *v))), r))
                .child(field_row("Box from ATR", None, toggle("atr", pr.pnf_auto, cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.pnf_auto = *v))), r))
                .child(field_row("Reversal", None, segmented("rev", &["1", "2", "3", "5"], [1, 2, 3, 5].iter().position(|x| *x == pr.pnf_reversal).unwrap_or(2), cx.listener(|p, i: &usize, _, cx| set(p, cx, |pr| pr.pnf_reversal = [1, 2, 3, 5][*i]))), r))
                .child(field_row("Method", Some("close, high-low, low-high, OHLC".into()), segmented("meth", &methods, mi, cx.listener(move |p, i: &usize, _, cx| set(p, cx, |pr| pr.pnf_method = methods[*i].into()))), r))
                .child(field_row("Scale", None, segmented("scale", &["Log (percent)", "Points"], if pr.pnf_points { 1 } else { 0 }, cx.listener(|p, i: &usize, _, cx| set(p, cx, |pr| pr.pnf_points = *i == 1))), r))
                .child(heading("Candles"))
                .child(field_row("Extended hours", None, toggle("ext", pr.ext, cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.ext = *v))), r))
                .child(t::body("Research picks these up when it opens; the chart's own switches change them live.", 10.5, t::faint()))
                .into_any_element()
        }
        4 => hotkeys(p, w, cx, &pr),
        5 => div()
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
            .into_any_element(),
        _ => div()
            .flex()
            .flex_col()
            .child(heading("Reports"))
            .child(field_row(
                "Crash reports",
                Some("off by default".into()),
                toggle(
                    "crash",
                    pr.crash_reports,
                    cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.crash_reports = *v)),
                ),
                r,
            ))
            .child(field_row(
                "Usage telemetry",
                Some("off by default".into()),
                toggle(
                    "tele",
                    pr.telemetry,
                    cx.listener(|p, v: &bool, _, cx| set(p, cx, |pr| pr.telemetry = *v)),
                ),
                r,
            ))
            .into_any_element(),
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(tabs)
        .child(scroll("settings-body", body))
        .into_any_element()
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
                    nt_kit::overlay::ToastKind::Ok,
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
