//! Overlays: menus, prompts, the modal, notices, the hotkeys sheet and the hints.

use super::*;

impl Shell {
    pub(super) fn show_menu(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        entries: Vec<Entry>,
        width: f32,
        f: PickCb,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = cx.new(|cx| {
            let mut m = Menu::new(entries, cx);
            m.width = width;
            m
        });
        let mut f = Some(f);
        let sub = cx.subscribe_in(&menu, w, move |s: &mut Shell, _, e: &MenuEvent, w, cx| {
            s.ctx_menu = None;
            s.focus_market(w, cx);
            if let MenuEvent::Pick(id) = e
                && let Some(f) = f.take()
            {
                let id = id.to_string();
                w.defer(cx, move |w, cx| f(&id, w, cx));
            }
            cx.notify();
        });
        w.focus(&menu.focus_handle(cx), cx);
        self.ctx_menu = Some((menu, at, sub));
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn show_prompt(
        &mut self,
        title: String,
        body: String,
        initial: String,
        ok: String,
        f: TextCb,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let mut i = TextInput::new(cx, "name");
            i.set_text(initial, cx);
            i
        });
        let sub = cx.subscribe_in(&input, w, |s: &mut Shell, _, e: &InputEvent, w, cx| match e {
            InputEvent::Submit(_) => s.prompt_ok(w, cx),
            InputEvent::Cancel => {
                s.prompt = None;
                s.focus_market(w, cx);
                cx.notify();
            }
            InputEvent::Changed(_)
            | InputEvent::Up
            | InputEvent::Down
            | InputEvent::Tab
            | InputEvent::Focus
            | InputEvent::Blur => {}
        });
        w.focus(&input.focus_handle(cx), cx);
        self.prompt = Some(Prompt {
            title: title.into(),
            body: body.into(),
            ok: ok.into(),
            input,
            cb: Some(f),
            _sub: sub,
        });
        cx.notify();
    }

    pub(super) fn prompt_ok(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut p) = self.prompt.take() else { return };
        let text = p.input.read(cx).text().trim().to_string();
        if text.is_empty() {
            self.prompt = Some(p);
            return;
        }
        if let Some(f) = p.cb.take() {
            w.defer(cx, move |w, cx| f(text, w, cx));
        }
        self.focus_market(w, cx);
        cx.notify();
    }

    pub(super) fn prompt_el(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.prompt.as_ref()?;
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .when(!p.body.is_empty(), |d| d.child(t::body(p.body.clone(), 12.0, t::text_a(0.8))))
            .child(p.input.clone());
        let buttons = vec![
            btn("prompt-cancel", "Cancel")
                .kbd("Esc")
                .on_click(cx.listener(|s, _, w, cx| {
                    s.prompt = None;
                    s.focus_market(w, cx);
                    cx.notify();
                }))
                .into_any_element(),
            btn("prompt-ok", p.ok.clone())
                .kbd("↩")
                .primary()
                .on_click(cx.listener(|s, _, w, cx| s.prompt_ok(w, cx)))
                .into_any_element(),
        ];
        Some(
            div()
                .key_context("Modal")
                .child(modal("prompt", p.title.clone(), 380.0, body, buttons))
                .absolute()
                .size_full()
                .into_any_element(),
        )
    }

    pub(super) fn modal_ok(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.modal.take() else { return };
        if let Some(word) = m.word {
            let typed = self
                .modal_input
                .as_ref()
                .map(|(i, _)| i.read(cx).text().to_string())
                .unwrap_or_default();
            if typed.trim() != word {
                if let Some((i, _)) = &self.modal_input {
                    i.update(cx, |i, cx| {
                        i.error = Some(format!("type {word}").into());
                        cx.notify();
                    });
                }
                self.modal = Some(m);
                return;
            }
        }
        self.modal_input = None;
        match m.action {
            ModalAction::Kill => {
                self.hub.update(cx, |h, _| h.log_cmd("kill"));
                self.halt(true, cx);
            }
            ModalAction::Quit => cx.quit(),
            ModalAction::None => {
                if let Some(f) = self.confirm_cb.take() {
                    w.defer(cx, move |w, cx| f(w, cx));
                }
            }
        }
        self.focus_market(w, cx);
        cx.notify();
    }

    pub(super) fn ensure_modal_input(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let needs = self.modal.as_ref().is_some_and(|m| m.word.is_some());
        if needs && self.modal_input.is_none() {
            let i = cx.new(|cx| TextInput::new(cx, "type the word"));
            let sub = cx.subscribe_in(&i, w, |s: &mut Shell, _, e: &InputEvent, w, cx| match e {
                InputEvent::Submit(_) => s.modal_ok(w, cx),
                InputEvent::Cancel => {
                    s.modal = None;
                    s.modal_input = None;
                    s.focus_market(w, cx);
                    cx.notify();
                }
                InputEvent::Changed(_)
                | InputEvent::Up
                | InputEvent::Down
                | InputEvent::Tab
                | InputEvent::Focus
                | InputEvent::Blur => {}
            });
            w.focus(&i.focus_handle(cx), cx);
            self.modal_input = Some((i, sub));
        }
    }

    /// The pop-ups of the paper account at the top right; a click opens the Market on the
    /// symbol. Each goes after twelve seconds.
    pub(super) fn notices_el(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.notices.retain(|n| n.at.elapsed() < Duration::from_secs(12));
        if self.notices.is_empty() {
            return None;
        }
        w.request_animation_frame();
        Some(
            div()
                .absolute()
                .top(px(54.))
                .right(px(14.))
                .w(px(340.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .children(self.notices.iter().enumerate().map(|(i, n)| {
                    let sym = n.symbol.clone();
                    let c = match n.good {
                        Some(true) => t::up_c(),
                        Some(false) => t::down_c(),
                        None => t::acc_hi(),
                    };
                    div()
                        .id(("notice", i))
                        .occlude()
                        .p(px(10.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .bg(t::bg1())
                        .border_1()
                        .border_color(t::alpha(c, 0.7))
                        .shadow_lg()
                        .cursor_pointer()
                        .hover(|d| d.bg(t::c(0.08)))
                        .child(cap(n.title.clone(), 10.5, c))
                        .child(t::body(n.body.clone(), 11.0, t::text_a(0.8)))
                        .child(num("click: the chart", 9.0, t::faint()))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.notices.retain(|x| x.symbol != sym);
                            s.hub.update(cx, |h, cx| h.set_symbol(&sym, cx));
                            s.set_section(Section::Market, w, cx);
                        }))
                }))
                .into_any_element(),
        )
    }

    // ── overlays ────────────────────────────────────────────────────────────

    pub(super) fn hotkeys_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let overrides = self.hub.read(cx).prefs.hotkeys.clone();
        let mut groups: Vec<(&str, Vec<(String, String)>)> = Vec::new();
        for c in cmds::CMDS {
            let k = overrides.get(c.id).cloned().unwrap_or_else(|| c.key.to_string());
            if k.is_empty() {
                continue;
            }
            let entry = (key_label(&k), c.label.replace("{symbol}", "symbol"));
            if let Some(g) = groups.iter_mut().find(|g| g.0 == c.group) {
                g.1.push(entry);
            } else {
                groups.push((c.group, vec![entry]));
            }
        }
        groups.push((
            "Lists and tables",
            vec![
                ("J / K".into(), "row down / up".into()),
                ("G G / ⇧G".into(), "first / last".into()),
                ("⌃D / ⌃U".into(), "half a page".into()),
                ("/".into(), "search".into()),
                ("↩".into(), "open".into()),
                ("Space".into(), "mark".into()),
                ("Y".into(), "copy the row".into()),
                ("S".into(), "sort by the next column".into()),
            ],
        ));
        groups.push((
            "Everywhere",
            vec![
                ("F / ⇧F".into(), "hint mode".into()),
                (":".into(), "command line".into()),
                ("Esc".into(), "close the top thing".into()),
                ("⌃W H / L".into(), "focus region".into()),
            ],
        ));
        modal(
            "hotkeys-overlay",
            "Hotkeys",
            980.0,
            div().flex().flex_wrap().gap(px(18.)).children(groups.into_iter().map(|(g, v)| {
                div()
                    .w(px(290.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(cap(g.to_uppercase(), 10.0, t::acc_hi()))
                    .children(v.into_iter().map(|(k, l)| {
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(div().w(px(84.)).child(num(k, 10.5, t::text())))
                            .child(t::body(l, 10.5, t::text_a(0.7)))
                    }))
            })),
            vec![
                btn("hk-close", "Close")
                    .kbd("Esc")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.hotkeys = false;
                        cx.notify();
                    }))
                    .into_any_element(),
            ],
        )
        .into_any_element()
    }

    pub(super) fn modal_el(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.ensure_modal_input(w, cx);
        let m = self.modal.as_ref()?;
        let input = self.modal_input.as_ref().map(|(i, _)| i.clone());
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(t::body(m.body.clone(), 12.5, t::text_a(0.86)))
            .children(m.extra.clone())
            .when_some(m.word, |d, wd| d.child(cap(format!("TYPE {wd}"), 9.5, t::faint())))
            .children(input);
        let mut ok = btn("modal-ok", m.ok.clone())
            .kbd("↩")
            .on_click(cx.listener(|s, _, w, cx| s.modal_ok(w, cx)));
        ok = if m.danger { ok.danger().active(true) } else { ok.primary() };
        let mut buttons = vec![
            btn("modal-cancel", "Cancel")
                .kbd("Esc")
                .on_click(cx.listener(|s, _, w, cx| {
                    s.modal = None;
                    s.confirm_cb = None;
                    s.modal_input = None;
                    s.focus_market(w, cx);
                    cx.notify();
                }))
                .into_any_element(),
        ];
        if matches!(m.action, ModalAction::Quit) {
            buttons.push(
                btn("modal-hide", "Hide in the menu bar")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.modal = None;
                        cx.hide();
                    }))
                    .into_any_element(),
            );
        }
        buttons.push(ok.into_any_element());
        Some(
            div()
                .key_context("Modal")
                .child(modal("modal", m.title.clone(), 520.0, body, buttons))
                .absolute()
                .size_full()
                .into_any_element(),
        )
    }

    /// Hint mode: letters over everything that registered itself last frame.
    pub(super) fn hints_el(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let typed = self.hints.clone()?;
        let labels = norsty_ui::hints::labels(self.hint_targets.len());
        Some(
            div()
                .absolute()
                .size_full()
                .occlude()
                .bg(t::alpha(t::bg0(), 0.3))
                .children(
                    self.hint_targets
                        .iter()
                        .zip(labels)
                        .filter(|(_, l)| l.starts_with(&typed))
                        .map(|((b, _), label)| {
                            div()
                                .absolute()
                                .left(b.origin.x)
                                .top(b.origin.y)
                                .px(px(3.))
                                .bg(t::acc_hi())
                                .border_1()
                                .border_color(t::bg0())
                                .child(num(label.to_uppercase(), 10.5, t::bg0()))
                        }),
                )
                .child(div().absolute().bottom(px(40.)).left(relative(0.45)).child(cap(
                    format!("HINTS · {typed}_ · ESC"),
                    11.0,
                    t::acc_hi(),
                )))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, _, cx| {
                        s.hints = None;
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
    }

    pub(super) fn on_hint_key(
        &mut self,
        e: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(typed) = self.hints.as_mut() else { return };
        let k = e.keystroke.key.clone();
        if k == "escape" {
            self.hints = None;
        } else if k.len() == 1 {
            typed.push_str(&k);
            let t2 = typed.clone();
            let labels = norsty_ui::hints::labels(self.hint_targets.len());
            if let Some(i) = labels.iter().position(|l| *l == t2) {
                self.hints = None;
                let action = self.hint_targets[i].1.to_string();
                if let Some(sym) = action.strip_prefix("sym:") {
                    let sym = sym.to_string();
                    self.hub.update(cx, |h, cx| h.set_symbol(&sym, cx));
                } else if let Some(c) = cmds::by_id(&action) {
                    self.run(c.id, w, cx);
                } else {
                    self.run_line(&action, w, cx);
                }
            } else if !labels.iter().any(|l| l.starts_with(&t2)) {
                self.hints = None;
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
}
