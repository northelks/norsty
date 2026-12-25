//! One view type for all places: a key picks the render function, and the page keeps
//! the small state those functions need (tabs, a picked row, text fields made on first
//! use, numbers and flags by name). It redraws when the hub changes.

use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError};

use gpui::{
    AnyElement, App, Context, Entity, Render, SharedString, Subscription, Window, div, prelude::*,
    px,
};
use norsty_ui::input::{InputEvent, TextInput};
use norsty_ui::theme as t;

use norsty_proto::methods::Method;

use super::Arg;
use crate::feed::Answer;
use crate::hub::{Hub, hub};

/// An answer of the core as the page keeps it, whatever its type.
type Kept = Result<Rc<dyn Any>, String>;
/// A call under way: its answer once it came.
type Job = Box<dyn Fn() -> Option<Kept>>;

pub struct Page {
    pub key: &'static str,
    pub arg: Option<Arg>,
    pub hub: Entity<Hub>,
    pub tab: usize,
    /// The view inside the tab.
    pub sub: usize,
    pub picked: Option<usize>,
    pub inputs: HashMap<&'static str, Entity<TextInput>>,
    pub nums: HashMap<&'static str, f64>,
    pub flags: HashMap<&'static str, bool>,
    pub strs: HashMap<&'static str, String>,
    /// The Strategies section: the code, the settings turned, the talks with Claude.
    pub lab: super::strategies::Lab,
    pub focus_slot: Option<gpui::FocusHandle>,
    /// The core's calls by name, and their answers.
    jobs: HashMap<&'static str, Job>,
    data: HashMap<&'static str, Kept>,
    subs: Vec<Subscription>,
    _poll: Option<gpui::Task<()>>,
}

impl Page {
    pub fn new(key: &'static str, arg: Option<Arg>, cx: &mut Context<Self>) -> Self {
        let hub = hub(cx);
        let subs = vec![cx.observe(&hub, |_, _, cx| cx.notify())];
        let tab = match arg {
            Some(Arg::Tab(i)) => i,
            Some(Arg::Symbol(_)) | None => 0,
        };
        Self {
            key,
            arg,
            hub,
            tab,
            sub: 0,
            picked: None,
            inputs: HashMap::new(),
            nums: HashMap::new(),
            flags: HashMap::new(),
            strs: HashMap::new(),
            lab: super::strategies::Lab::default(),
            focus_slot: None,
            jobs: HashMap::new(),
            data: HashMap::new(),
            subs,
            _poll: None,
        }
    }

    /// Calls `M` of the core under `name` (once while it runs); the page redraws when the
    /// answer comes, and [`Page::read`] gives it.
    pub fn fetch<M: Method>(
        &mut self,
        name: &'static str,
        params: &M::Params,
        cx: &mut Context<Self>,
    ) {
        if !self.busy(name) {
            self.fetch_rx(name, crate::feed::call::<M>(params), cx);
        }
    }

    /// [`Page::fetch`], unless `name` was answered or failed already.
    pub fn fetch_once<M: Method>(
        &mut self,
        name: &'static str,
        params: &M::Params,
        cx: &mut Context<Self>,
    ) {
        if !self.data.contains_key(name) {
            self.fetch::<M>(name, params, cx);
        }
    }

    /// Waits under `name` for an answer that comes on `rx` (one job made by the caller).
    pub fn fetch_rx<T: 'static>(
        &mut self,
        name: &'static str,
        rx: Receiver<Answer<T>>,
        cx: &mut Context<Self>,
    ) {
        if self.busy(name) {
            return;
        }
        let job = move || match rx.try_recv() {
            Ok(answer) => Some(answer.map(|answer| Rc::new(answer) as Rc<dyn Any>)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("no answer came".to_owned())),
        };
        self.jobs.insert(name, Box::new(job));
        if self._poll.is_none() {
            self._poll = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                    let alive = this.update(cx, |p, cx| {
                        let done: Vec<(&'static str, Kept)> =
                            p.jobs.iter().filter_map(|(name, job)| Some((*name, job()?))).collect();
                        if !done.is_empty() {
                            cx.notify();
                        }
                        for (name, answer) in done {
                            p.jobs.remove(name);
                            p.data.insert(name, answer);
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
    pub fn read<T: 'static>(&self, name: &str) -> Option<Rc<T>> {
        self.data.get(name)?.as_ref().ok()?.clone().downcast().ok()
    }

    /// The answer of `name` or its failure, once: it is forgotten.
    pub fn take<T: 'static>(&mut self, name: &str) -> Option<Answer<Rc<T>>> {
        let answer = self.data.remove(name)?;
        Some(answer.and_then(|a| a.downcast().map_err(|_| format!("{name}: another answer"))))
    }

    /// Puts the answer of `from` aside under `to`, so a new one can be set beside it.
    pub fn keep(&mut self, from: &str, to: &'static str) {
        if let Some(answer) = self.data.get(from).cloned() {
            self.data.insert(to, answer);
        }
    }

    /// Forgets the answer of `name`.
    pub fn forget(&mut self, name: &str) {
        self.data.remove(name);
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
        let _timed = norsty_ui::diag::span(self.key);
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
        .child(norsty_ui::tabs(
            "page-tabs",
            &items,
            p.tab,
            cx.listener(|p, i: &usize, _, cx| {
                if p.tab != *i {
                    // A tab's views are its own: another tab starts at its first.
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
