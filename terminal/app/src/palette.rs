//! The Cmd-K palette and the `:` line (`palette.dart`, `ticker_search.dart`,
//! `command_line.dart`): one field, results from tickers (symbol, then company name),
//! places and commands; arrows move, Enter runs, Esc closes. In `:` mode the text is a
//! command line: `symbol AMD`, `tf 1H`, `venue emu`, or any command's CLI name.

use gpui::{
    AnimationExt, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Render, SharedString,
    Subscription, Window, div, prelude::*, px, relative,
};
use norsty_ui::input::{InputEvent, TextInput};
use norsty_ui::theme::{self as t, cap, num};
use norsty_ui::{Icon, icon};

use crate::cmds::{CMDS, key_label};
use crate::hub::hub;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    Everything,
    Tickers,
    Commands,
    Line,
}

#[derive(Debug, Clone)]
pub enum Pick {
    Symbol(String),
    Command(&'static str),
    Line(String),
}

#[derive(Debug, Clone)]
pub enum PaletteEvent {
    Pick(Pick),
    Close,
}

struct Item {
    pick: Pick,
    title: SharedString,
    sub: SharedString,
    icon: Icon,
    key: SharedString,
}

pub struct Palette {
    pub mode: PaletteMode,
    input: Entity<TextInput>,
    items: Vec<Item>,
    hi: usize,
    focus: FocusHandle,
    history: Vec<String>,
    hist_i: Option<usize>,
    _sub: Subscription,
}

impl EventEmitter<PaletteEvent> for Palette {}
impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Palette {
    pub fn new(
        mode: PaletteMode,
        history: Vec<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ph = match mode {
            PaletteMode::Everything => "Tickers, places, commands…",
            PaletteMode::Tickers => "Ticker or company…",
            PaletteMode::Commands => "Command…",
            PaletteMode::Line => "symbol AMD · tf 1H · open settings · help",
        };
        let input = cx.new(|cx| {
            let mut i = TextInput::new(cx, ph);
            i.size = 15.0;
            i
        });
        let sub = cx.subscribe_in(&input, w, |p: &mut Palette, _, e: &InputEvent, _, cx| match e {
            InputEvent::Changed(s) => {
                p.hi = 0;
                p.refresh(s, cx);
            }
            InputEvent::Submit(s) => p.submit(s, cx),
            InputEvent::Cancel => cx.emit(PaletteEvent::Close),
            InputEvent::Up => {
                if p.mode == PaletteMode::Line && !p.history.is_empty() {
                    let i = p.hist_i.map_or(p.history.len() - 1, |i| i.saturating_sub(1));
                    p.hist_i = Some(i);
                    let s = p.history[i].clone();
                    p.input.update(cx, |inp, cx| inp.set_text(s, cx));
                } else {
                    p.hi = p.hi.saturating_sub(1);
                    cx.notify();
                }
            }
            InputEvent::Down | InputEvent::Tab => {
                p.hi = (p.hi + 1).min(p.items.len().saturating_sub(1));
                cx.notify();
            }
            InputEvent::Focus | InputEvent::Blur => {}
        });
        let focus = cx.focus_handle();
        let mut p =
            Self { mode, input, items: Vec::new(), hi: 0, focus, history, hist_i: None, _sub: sub };
        p.refresh("", cx);
        p
    }

    fn refresh(&mut self, q: &str, cx: &mut Context<Self>) {
        let q = q.trim().to_lowercase();
        let h = hub(cx).read(cx);
        let sym = h.symbol.clone();
        let mut items = Vec::new();
        if matches!(self.mode, PaletteMode::Everything | PaletteMode::Tickers) {
            let mut syms: Vec<(u8, &crate::data::Symbol)> = h
                .world
                .symbols
                .iter()
                .filter_map(|s| {
                    let sl = s.s.to_lowercase();
                    let rank = if q.is_empty() {
                        3
                    } else if sl == q {
                        0
                    } else if sl.starts_with(&q) {
                        1
                    } else if s.name.to_lowercase().contains(&q) {
                        2
                    } else {
                        return None;
                    };
                    Some((rank, s))
                })
                .collect();
            syms.sort_by_key(|(r, s)| (*r, s.s.clone()));
            let take = if self.mode == PaletteMode::Tickers {
                40
            } else if q.is_empty() {
                6
            } else {
                12
            };
            for (_, s) in syms.into_iter().take(take) {
                let q = h.world.quote(&s.s);
                items.push(Item {
                    pick: Pick::Symbol(s.s.clone()),
                    title: s.s.clone().into(),
                    sub: format!(
                        "{} · {} · {}",
                        s.name,
                        s.sector,
                        q.map_or(String::new(), |q| format!(
                            "{:.2} {:+.2}%",
                            q.px,
                            q.chg() * 100.0
                        ))
                    )
                    .into(),
                    icon: Icon::Candles,
                    key: "".into(),
                });
            }
        }
        if matches!(self.mode, PaletteMode::Everything | PaletteMode::Commands | PaletteMode::Line)
        {
            let words: Vec<&str> = q.split_whitespace().collect();
            for c in CMDS.iter().filter(|c| c.palette || self.mode == PaletteMode::Line) {
                let label = c.label.replace("{symbol}", &sym);
                let hay = format!("{} {} {}", label.to_lowercase(), c.cli, c.group.to_lowercase());
                let first = words.first().copied().unwrap_or("");
                let ok = if self.mode == PaletteMode::Line {
                    first.is_empty() || c.cli.starts_with(first) || hay.contains(first)
                } else {
                    words.iter().all(|w| hay.contains(w))
                };
                if ok {
                    let key =
                        h.prefs.hotkeys.get(c.id).cloned().unwrap_or_else(|| c.key.to_string());
                    items.push(Item {
                        pick: Pick::Command(c.id),
                        title: if self.mode == PaletteMode::Line {
                            format!(":{}", c.cli).into()
                        } else {
                            label.clone().into()
                        },
                        sub: if self.mode == PaletteMode::Line {
                            label.into()
                        } else {
                            c.group.into()
                        },
                        icon: c.icon,
                        key: if key.is_empty() { "".into() } else { key_label(&key).into() },
                    });
                }
            }
        }
        self.items = items;
        self.hi = self.hi.min(self.items.len().saturating_sub(1));
        cx.notify();
    }

    fn submit(&mut self, s: &str, cx: &mut Context<Self>) {
        if self.mode == PaletteMode::Line {
            let s = s.trim().trim_start_matches(':').to_string();
            if s.is_empty() {
                if let Some(it) = self.items.get(self.hi) {
                    cx.emit(PaletteEvent::Pick(it.pick.clone()));
                }
                return;
            }
            cx.emit(PaletteEvent::Pick(Pick::Line(s)));
            return;
        }
        if let Some(it) = self.items.get(self.hi) {
            cx.emit(PaletteEvent::Pick(it.pick.clone()));
        }
    }
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match self.mode {
            PaletteMode::Everything => "SEARCH",
            PaletteMode::Tickers => "TICKERS",
            PaletteMode::Commands => "COMMANDS",
            PaletteMode::Line => "COMMAND LINE",
        };
        let hi = self.hi;
        div()
            .track_focus(&self.focus)
            .w(px(680.))
            .max_h(relative(0.7))
            .bg(t::bg1())
            .border_1()
            .border_color(t::c(0.5))
            .occlude()
            .relative()
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(PaletteEvent::Close)))
            .child(norsty_ui::corners(t::acc_hi(), 10.0))
            .child(
                div()
                    .px(px(14.))
                    .pt(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(cap(title, 10.0, t::acc_hi()))
                    .child(div().flex_1())
                    .child(num("↑↓ MOVE · ↩ RUN · ESC CLOSE", 9.0, t::faint())),
            )
            .child(
                div()
                    .px(px(12.))
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(self.mode == PaletteMode::Line, |d| d.child(num(":", 16.0, t::acc_hi())))
                    .child(self.input.clone()),
            )
            .child(
                div()
                    .id("palette-items")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .pb(px(6.))
                    .children(self.items.iter().enumerate().map(|(i, it)| {
                        let on = i == hi;
                        let pick = it.pick.clone();
                        div()
                            .id(("pal", i))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .px(px(14.))
                            .py(px(5.))
                            .when(on, |d| d.bg(t::c(0.16)))
                            .hover(|s| s.bg(t::c(0.09)))
                            .cursor_pointer()
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(PaletteEvent::Pick(pick.clone()))
                            }))
                            .child(icon(it.icon, 14.0, if on { t::acc_hi() } else { t::dim() }))
                            .child(div().w(px(220.)).flex_shrink_0().child(
                                if matches!(it.pick, Pick::Symbol(_)) {
                                    num(
                                        it.title.clone(),
                                        13.0,
                                        if on { t::acc_hi() } else { t::text() },
                                    )
                                } else {
                                    t::body(
                                        it.title.clone(),
                                        12.5,
                                        if on { t::acc_hi() } else { t::text_a(0.9) },
                                    )
                                },
                            ))
                            .child(
                                div().flex_1().min_w(px(0.)).overflow_hidden().child(
                                    t::body(it.sub.clone(), 11.0, t::faint())
                                        .whitespace_nowrap()
                                        .text_ellipsis(),
                                ),
                            )
                            .child(num(it.key.clone(), 10.0, t::dim()))
                    })),
            )
            .with_animation(
                "palette-in",
                gpui::Animation::new(norsty_ui::motion::BASE).with_easing(norsty_ui::motion::ease),
                |d, k| d.opacity(k).mt(px(-12.0 * (1.0 - k))),
            )
    }
}
