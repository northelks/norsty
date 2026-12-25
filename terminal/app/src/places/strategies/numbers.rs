//! The numbers of a strategy as lines of its code with a field in the place of each value:
//! typed, stepped with the arrow keys or taken from a list. A setting turned is taken by the
//! next run; a constant is compiled in, so it is written into the source.

use std::collections::HashMap;

use gpui::{AnyElement, Context, Entity, ScrollHandle, Subscription, div, prelude::*, px};
use norsty_proto::methods::StrategiesWrite;
use norsty_proto::strategies::{CodeFile, StrategyCode, StrategyRow, WriteArgs};
use norsty_ui::input::{InputEvent, TextInput};
use norsty_ui::theme::{self as t};
use norsty_ui::{Icon, btn, icon};

use super::super::page::Page;

/// The fields of the numbers, by strategy and name.
#[derive(Default)]
pub(super) struct Numbers {
    fields: HashMap<String, Field>,
    /// The number whose list is open.
    choosing: Option<String>,
    list: ScrollHandle,
}

impl Numbers {
    /// Closes the open list.
    pub(super) fn close(&mut self) {
        self.choosing = None;
    }
}

struct Field {
    input: Entity<TextInput>,
    /// The value it was given last: the code's changes when somebody writes there.
    given: usize,
    _heard: Subscription,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Turned for the next run.
    Setting,
    /// Compiled in.
    Constant,
}

/// A number of the open strategy.
#[derive(Debug, Clone)]
struct Number {
    strategy: String,
    name: String,
    what: String,
    kind: Kind,
    /// The value in the code.
    usual: usize,
    least: usize,
    most: usize,
    step: usize,
    /// Its line in the file, from 1.
    line: usize,
}

/// Windows of trading days people know by name.
const WINDOWS: [(usize, &str); 8] = [
    (5, "a week"),
    (10, "two weeks"),
    (21, "a month"),
    (42, "two months"),
    (63, "a quarter"),
    (126, "half a year"),
    (200, "the usual long average"),
    (252, "a year"),
];

impl Number {
    fn key(&self) -> String {
        format!("{}.{}", self.strategy, self.name)
    }

    /// `text` as a value it may have.
    fn read(&self, text: &str) -> Option<usize> {
        let value = text.trim().parse().ok()?;
        (self.least..=self.most).contains(&value).then_some(value)
    }

    /// What its list offers: the steps of a setting, the known windows of a constant.
    fn choices(&self) -> Vec<(usize, &'static str)> {
        let mut choices: Vec<(usize, &str)> = match self.kind {
            Kind::Setting => {
                (self.least..=self.most).step_by(self.step.max(1)).map(|v| (v, "")).collect()
            }
            Kind::Constant => WINDOWS.to_vec(),
        };
        if !choices.iter().any(|(value, _)| *value == self.usual) {
            choices.push((self.usual, ""));
            choices.sort_unstable();
        }
        choices
    }
}

fn numbers(open: &StrategyRow, code: &StrategyCode, file: &CodeFile) -> Vec<Number> {
    let line = |mark: String| file.text.lines().position(|l| l.contains(&mark)).map(|at| at + 1);
    let settings = open.params.iter().map(|param| Number {
        strategy: open.name.clone(),
        name: param.name.clone(),
        what: param.what.clone(),
        kind: Kind::Setting,
        usual: param.usual,
        least: param.least,
        most: param.most,
        step: param.step,
        line: line(format!("Param::new(\"{}\"", param.name)).unwrap_or_default(),
    });
    let constants = code.constants.iter().map(|constant| Number {
        strategy: open.name.clone(),
        name: constant.name.clone(),
        what: constant.what.clone(),
        kind: Kind::Constant,
        usual: constant.value,
        least: 1,
        most: 5000,
        step: 1,
        line: line(format!("const {}:", constant.name)).unwrap_or_default(),
    });
    settings.chain(constants).collect()
}

/// The numbers of `file`, the open strategy's own.
pub(super) fn rows(
    p: &mut Page,
    open: &StrategyRow,
    code: &StrategyCode,
    file: &CodeFile,
    cx: &mut Context<Page>,
) -> Vec<AnyElement> {
    numbers(open, code, file)
        .into_iter()
        .map(|number| row(p, number, code.source.is_some(), cx))
        .collect()
}

/// Keeps `value` for the next run; the usual one needs no keeping.
fn turn(p: &mut Page, number: &Number, value: usize) {
    let settings = p.lab.settings.entry(number.strategy.clone()).or_default();
    if value == number.usual {
        settings.remove(&number.name);
    } else {
        settings.insert(number.name.clone(), value);
    }
}

fn write(p: &mut Page, number: &Number, value: usize, cx: &mut Context<Page>) {
    let args = WriteArgs { strategy: number.strategy.clone(), param: number.name.clone(), value };
    p.fetch::<StrategiesWrite>("written", &args, cx);
}

/// Puts `value` into the field, which hears it as if it were typed.
fn put(p: &Page, key: &str, value: usize, cx: &mut Context<Page>) {
    if let Some(field) = p.lab.numbers.fields.get(key) {
        field.input.update(cx, |input, cx| input.set_text(value.to_string(), cx));
    }
}

fn field(p: &mut Page, number: &Number, cx: &mut Context<Page>) -> Entity<TextInput> {
    let key = number.key();
    if let Some(field) = p.lab.numbers.fields.get_mut(&key) {
        if field.given != number.usual {
            field.given = number.usual;
            field.input.update(cx, |input, cx| input.set_text(number.usual.to_string(), cx));
        }
        return field.input.clone();
    }
    let turned = p.lab.settings.get(&number.strategy).and_then(|s| s.get(&number.name));
    let value = turned.copied().unwrap_or(number.usual);
    let input = cx.new(|cx| {
        let mut input = TextInput::new(cx, "");
        input.bare = true;
        input.face = Some(norsty_ui::code::FACE.into());
        input.size = norsty_ui::code::SIZE;
        input.set_text(value.to_string(), cx);
        input
    });
    let (heard, at) = (number.clone(), key.clone());
    let sub = cx.subscribe(&input, move |p: &mut Page, input, event: &InputEvent, cx| {
        let typed = heard.read(&input.read(cx).text());
        match event {
            InputEvent::Changed(_) => {
                if let (Kind::Setting, Some(value)) = (heard.kind, typed) {
                    turn(p, &heard, value);
                }
            }
            InputEvent::Submit(_) => {
                if let (Kind::Constant, Some(value)) = (heard.kind, typed) {
                    write(p, &heard, value, cx);
                }
            }
            InputEvent::Up => {
                if let Some(value) = typed {
                    put(p, &at, (value + heard.step).min(heard.most), cx);
                }
            }
            InputEvent::Down => {
                if let Some(value) = typed {
                    put(p, &at, value.saturating_sub(heard.step).max(heard.least), cx);
                }
            }
            InputEvent::Cancel => put(p, &at, heard.usual, cx),
            InputEvent::Tab | InputEvent::Focus | InputEvent::Blur => {}
        }
        cx.notify();
    });
    let field = Field { input: input.clone(), given: number.usual, _heard: sub };
    p.lab.numbers.fields.insert(key, field);
    input
}

fn row(p: &mut Page, number: Number, writable: bool, cx: &mut Context<Page>) -> AnyElement {
    let input = field(p, &number, cx);
    let key = number.key();
    let typed = number.read(&input.read(cx).text());
    let away = typed != Some(number.usual);
    let choosing = p.lab.numbers.choosing.as_ref() == Some(&key);
    let edge = match typed {
        None => t::alert(),
        Some(_) if away => t::mvp(),
        Some(_) => t::c(0.13),
    };
    let note = match (typed, number.kind) {
        (None, _) => format!("from {} to {}", number.least, number.most),
        (Some(_), Kind::Setting) if away => format!("the code says {}", number.usual),
        (Some(_), Kind::Constant) if away => "Enter writes it into the code".to_owned(),
        (Some(_), _) => number.what.clone(),
    };
    let id = |what: &str| norsty_ui::intern(&format!("{what}:{key}"));
    let toggle = {
        let key = key.clone();
        let at = number.choices().iter().position(|(value, _)| Some(*value) == typed);
        cx.listener(move |p: &mut Page, _: &gpui::ClickEvent, _, cx| {
            p.lab.numbers.choosing = (!choosing).then(|| key.clone());
            p.lab.numbers.list.scroll_to_item(at.unwrap_or_default());
            cx.notify();
        })
    };
    let value = div()
        .relative()
        .w(px(84.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .pl(px(7.))
        .border_1()
        .border_color(edge)
        .bg(t::c(0.03))
        .child(div().flex_1().min_w(px(0.)).opacity(if away { 1. } else { 0.75 }).child(input))
        .child(
            div()
                .id(id("open"))
                .px(px(5.))
                .py(px(3.))
                .cursor_pointer()
                .hover(|d| d.bg(t::c(0.12)))
                .child(icon(Icon::ChevronDown, 10.0, t::dim()))
                .on_click(toggle),
        )
        .when(choosing, |d| d.child(list(&number, typed, &p.lab.numbers.list, cx)));
    let write_it = typed.filter(|_| away).map(|value| {
        let number = number.clone();
        btn(id("write"), "Write")
            .small()
            .disabled(!writable)
            .tip("Makes it the value in the source; Build runs it")
            .on_click(cx.listener(move |p, _, _, cx| write(p, &number, value, cx)))
    });
    let back = away.then(|| {
        let (key, usual) = (key.clone(), number.usual);
        btn(id("back"), "Back").small().on_click(cx.listener(move |p, _, _, cx| {
            put(p, &key, usual, cx);
            cx.notify();
        }))
    });
    let constant = number.kind == Kind::Constant;
    div()
        .flex()
        .items_center()
        .h(px(26.))
        .pr(px(12.))
        .font_family(norsty_ui::code::FACE)
        .text_size(px(norsty_ui::code::SIZE * t::scale()))
        .child(
            div()
                .w(px(norsty_ui::code::gutter()))
                .flex_shrink_0()
                .pr(px(norsty_ui::code::SIZE * t::scale()))
                .flex()
                .justify_end()
                .text_color(t::c(0.3))
                .child(number.line.to_string()),
        )
        .child(
            div()
                .w(px(116.))
                .flex_shrink_0()
                .text_color(if constant { t::alpha(t::rust(), 0.6) } else { t::text_a(0.6) })
                .child(number.name.clone()),
        )
        .child(value)
        .child(div().flex_1().min_w(px(0.)).pl(px(12.)).truncate().child(t::body(
            note,
            11.5,
            if away { t::mvp() } else { t::text_a(0.38) },
        )))
        .child(div().flex().flex_shrink_0().gap(px(6.)).children(back).children(write_it))
        .into_any_element()
}

/// The values to take without typing, under the field.
fn list(
    number: &Number,
    now: Option<usize>,
    scroll: &ScrollHandle,
    cx: &mut Context<Page>,
) -> AnyElement {
    let key = number.key();
    let rows = number.choices().into_iter().enumerate().map(|(i, (value, word))| {
        let key = key.clone();
        let on = Some(value) == now;
        div()
            .id(("choice", i))
            .flex()
            .gap(px(10.))
            .px(px(8.))
            .py(px(3.))
            .cursor_pointer()
            .when(on, |d| d.bg(t::alpha(t::mvp(), 0.18)))
            .hover(|d| d.bg(t::c(0.12)))
            .child(div().w(px(34.)).flex_shrink_0().child(value.to_string()))
            .child(t::body(
                if value == number.usual { "in the code" } else { word },
                11.0,
                t::text_a(0.6),
            ))
            .on_click(cx.listener(move |p, _, _, cx| {
                put(p, &key, value, cx);
                p.lab.numbers.choosing = None;
                cx.notify();
            }))
    });
    gpui::deferred(
        div()
            .id("choices")
            .occlude()
            .absolute()
            .top(px(26.))
            .left(px(-1.))
            .w(px(190.))
            .max_h(px(264.))
            .overflow_y_scroll()
            .track_scroll(scroll)
            .bg(t::bg1())
            .border_1()
            .border_color(t::c(0.3))
            .on_mouse_down_out(cx.listener(|p, _, _, cx| {
                p.lab.numbers.choosing = None;
                cx.notify();
            }))
            .children(rows),
    )
    .into_any_element()
}
