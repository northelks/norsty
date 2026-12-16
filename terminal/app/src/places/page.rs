//! One view type for all places: a key picks the render function, and the page keeps
//! the small state those functions need (tabs, a picked row, text fields made on first
//! use, numbers and flags by name). It redraws when the hub changes.

use std::collections::HashMap;

use gpui::{
    AnyElement, App, Context, Entity, Render, SharedString, Subscription, Window, div, prelude::*,
    px,
};
use nt_kit::input::{InputEvent, TextInput};
use nt_kit::theme as t;

use super::Arg;
use crate::hub::{Hub, hub};

pub struct Page {
    pub key: &'static str,
    pub arg: Option<Arg>,
    pub hub: Entity<Hub>,
    pub tab: usize,
    pub sub: usize,
    pub picked: Option<usize>,
    pub inputs: HashMap<&'static str, Entity<TextInput>>,
    pub nums: HashMap<&'static str, f64>,
    pub flags: HashMap<&'static str, bool>,
    pub strs: HashMap<&'static str, String>,
    pub focus_slot: Option<gpui::FocusHandle>,
    pub geo: std::rc::Rc<std::cell::Cell<nt_charts::PnfGeo>>,
    /// `norsty data …` asked by name, and their answers.
    pub jobs: HashMap<&'static str, std::sync::mpsc::Receiver<Result<serde_json::Value, String>>>,
    pub data: HashMap<&'static str, Result<serde_json::Value, String>>,
    /// Answers already read as their wire type, by name; cleared when a new answer lands.
    typed: HashMap<&'static str, std::rc::Rc<dyn std::any::Any>>,
    subs: Vec<Subscription>,
    _poll: Option<gpui::Task<()>>,
}

impl Page {
    pub fn new(key: &'static str, arg: Option<Arg>, cx: &mut Context<Self>) -> Self {
        let hub = hub(cx);
        let subs = vec![cx.observe(&hub, |_, _, cx| cx.notify())];
        let (tab, sub) = match arg {
            Some(Arg::Tab(i)) => (i, 0),
            Some(Arg::View(i, sub)) => (i, sub),
            Some(Arg::Symbol(_)) | None => (0, 0),
        };
        Self {
            key,
            arg,
            hub,
            tab,
            sub,
            picked: None,
            inputs: HashMap::new(),
            nums: HashMap::new(),
            flags: HashMap::new(),
            strs: HashMap::new(),
            focus_slot: None,
            geo: Default::default(),
            jobs: HashMap::new(),
            data: HashMap::new(),
            typed: HashMap::new(),
            subs,
            _poll: None,
        }
    }

    /// Asks `norsty data <args>` under `name` (once while it runs); the answer lands in
    /// `data[name]` and the page redraws.
    pub fn fetch(&mut self, name: &'static str, args: Vec<String>, cx: &mut Context<Self>) {
        if self.jobs.contains_key(name) {
            return;
        }
        self.fetch_rx(name, crate::feed::data(args), cx);
    }

    /// Waits under `name` for an answer that comes on `rx` (one job made by the caller).
    pub fn fetch_rx(
        &mut self,
        name: &'static str,
        rx: std::sync::mpsc::Receiver<Result<serde_json::Value, String>>,
        cx: &mut Context<Self>,
    ) {
        if self.jobs.contains_key(name) {
            return;
        }
        self.jobs.insert(name, rx);
        if self._poll.is_none() {
            self._poll = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                    let alive = this.update(cx, |p, cx| {
                        let done: Vec<&'static str> = p
                            .jobs
                            .iter()
                            .filter_map(|(k, rx)| rx.try_recv().ok().map(|r| (k, r)))
                            .map(|(k, r)| {
                                p.data.insert(k, r);
                                p.typed.remove(k);
                                *k
                            })
                            .collect::<Vec<_>>();
                        let any = !done.is_empty();
                        for k in done {
                            p.jobs.remove(k);
                        }
                        if any {
                            cx.notify();
                        }
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            }));
        }
        cx.notify();
    }

    /// Whether `name` is being asked now.
    pub fn busy(&self, name: &str) -> bool {
        self.jobs.contains_key(name)
    }

    /// The answer of `name`, when it came and was good.
    pub fn got(&self, name: &str) -> Option<&serde_json::Value> {
        self.data.get(name).and_then(|r| r.as_ref().ok())
    }

    /// The answer of `name` read as its wire type `T`, once per answer. One that does not
    /// read becomes the failure of `name`.
    pub fn read<T: serde::de::DeserializeOwned + 'static>(
        &mut self,
        name: &'static str,
    ) -> Option<std::rc::Rc<T>> {
        let value = self.got(name)?;
        if let Some(typed) = self.typed.get(name).cloned()
            && let Ok(typed) = typed.downcast::<T>()
        {
            return Some(typed);
        }
        match serde_json::from_value::<T>(value.clone()) {
            Ok(typed) => {
                let typed = std::rc::Rc::new(typed);
                self.typed.insert(name, typed.clone());
                Some(typed)
            }
            Err(error) => {
                self.data.insert(name, Err(format!("the answer does not read: {error}")));
                None
            }
        }
    }

    /// The error of `name`, when it failed.
    pub fn failed(&self, name: &str) -> Option<&str> {
        self.data.get(name).and_then(|r| r.as_ref().err()).map(String::as_str)
    }

    pub fn h<'a>(&self, cx: &'a App) -> &'a Hub {
        self.hub.read(cx)
    }

    /// A text field by name, made on first use; its text lands in `strs[name]`.
    pub fn input(
        &mut self,
        name: &'static str,
        placeholder: &str,
        init: &str,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        if let Some(i) = self.inputs.get(name) {
            return i.clone();
        }
        let ph = placeholder.to_string();
        let init = init.to_string();
        let i = cx.new(|cx| {
            let mut i = TextInput::new(cx, ph);
            if !init.is_empty() {
                i.set_text(init, cx);
            }
            i.size = 12.0;
            i
        });
        self.strs.insert(name, i.read(cx).text().to_string());
        let sub = cx.subscribe(&i, move |p: &mut Page, _, e: &InputEvent, cx| {
            if let InputEvent::Changed(s) | InputEvent::Submit(s) = e {
                p.strs.insert(name, s.to_string());
                if matches!(e, InputEvent::Submit(_)) {
                    p.flags.insert("submitted", true);
                    p.strs.insert("submitted_by", name.to_string());
                }
                cx.notify();
            }
        });
        self.subs.push(sub);
        self.inputs.insert(name, i.clone());
        i
    }

    pub fn text(&self, name: &str) -> String {
        self.strs.get(name).cloned().unwrap_or_default()
    }

    pub fn num(&self, name: &str, d: f64) -> f64 {
        self.nums.get(name).copied().unwrap_or(d)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.flags.get(name).copied().unwrap_or(false)
    }
}

impl Render for Page {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timed = nt_kit::diag::span(self.key);
        let body = super::render(self, w, cx);
        div().size_full().text_color(t::text()).font_family(t::COND).child(body)
    }
}

/// A tab strip for a page.
pub fn page_tabs(p: &Page, names: &[&str], cx: &mut Context<Page>) -> AnyElement {
    let items: Vec<SharedString> =
        names.iter().map(|s| SharedString::from(s.to_string())).collect();
    div()
        .px(px(12.))
        .pt(px(6.))
        .border_b_1()
        .border_color(t::c(0.1))
        .child(nt_kit::tabs(
            "page-tabs",
            &items,
            p.tab,
            cx.listener(|p, i: &usize, _, cx| {
                if p.tab != *i {
                    // A tab's sub-views are its own: another tab starts at its first.
                    p.sub = 0;
                }
                p.tab = *i;
                p.picked = None;
                cx.notify();
            }),
        ))
        .into_any_element()
}

/// A scrolling body with padding.
pub fn scroll(id: &'static str, child: impl IntoElement) -> AnyElement {
    div()
        .id(id)
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .p(px(12.))
        .child(child)
        .into_any_element()
}

impl Page {
    pub fn geo_cell(&self) -> std::rc::Rc<std::cell::Cell<nt_charts::PnfGeo>> {
        self.geo.clone()
    }
}
