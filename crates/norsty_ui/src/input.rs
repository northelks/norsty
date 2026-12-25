//! Text fields (plan 3, "Input"): IME, selection, clipboard, undo, placeholder, error,
//! single-line or multi-line (long lines wrap). Adapted from GPUI's `examples/input.rs`
//! (Apache-2.0, Zed Industries) and grown: undo and redo, word moves, line moves, history
//! keys, events for the owner.

use std::ops::Range;

use gpui::{
    App, AvailableSpace, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    GlobalElementId, Hsla, IndentAdjustment, KeyBinding, LayoutId, LineFragment, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ShapedLine, SharedString, Style,
    TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, font, point, prelude::*,
    px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme::{self as t, MONO};

actions!(
    nt_input,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        Left,
        Right,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Paste,
        Cut,
        Copy,
        Undo,
        Redo,
        Submit,
        Newline,
        Cancel,
        Up,
        Down,
        Tab,
        ShowCharacterPalette
    ]
);

const CTX: &str = "Input";

/// Bind the field keys once at start.
pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some(CTX)),
        KeyBinding::new("delete", Delete, Some(CTX)),
        KeyBinding::new("alt-backspace", DeleteWordLeft, Some(CTX)),
        KeyBinding::new("ctrl-w", DeleteWordLeft, Some(CTX)),
        KeyBinding::new("left", Left, Some(CTX)),
        KeyBinding::new("right", Right, Some(CTX)),
        KeyBinding::new("alt-left", WordLeft, Some(CTX)),
        KeyBinding::new("alt-right", WordRight, Some(CTX)),
        KeyBinding::new("shift-left", SelectLeft, Some(CTX)),
        KeyBinding::new("shift-right", SelectRight, Some(CTX)),
        KeyBinding::new("alt-shift-left", SelectWordLeft, Some(CTX)),
        KeyBinding::new("alt-shift-right", SelectWordRight, Some(CTX)),
        KeyBinding::new("cmd-a", SelectAll, Some(CTX)),
        KeyBinding::new("cmd-left", Home, Some(CTX)),
        KeyBinding::new("home", Home, Some(CTX)),
        KeyBinding::new("ctrl-a", Home, Some(CTX)),
        KeyBinding::new("cmd-right", End, Some(CTX)),
        KeyBinding::new("end", End, Some(CTX)),
        KeyBinding::new("ctrl-e", End, Some(CTX)),
        KeyBinding::new("cmd-shift-left", SelectHome, Some(CTX)),
        KeyBinding::new("cmd-shift-right", SelectEnd, Some(CTX)),
        KeyBinding::new("cmd-v", Paste, Some(CTX)),
        KeyBinding::new("cmd-c", Copy, Some(CTX)),
        KeyBinding::new("cmd-x", Cut, Some(CTX)),
        KeyBinding::new("cmd-z", Undo, Some(CTX)),
        KeyBinding::new("cmd-shift-z", Redo, Some(CTX)),
        KeyBinding::new("enter", Submit, Some(CTX)),
        KeyBinding::new("shift-enter", Newline, Some(CTX)),
        KeyBinding::new("escape", Cancel, Some(CTX)),
        KeyBinding::new("up", Up, Some(CTX)),
        KeyBinding::new("down", Down, Some(CTX)),
        KeyBinding::new("tab", Tab, Some(CTX)),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, Some(CTX)),
    ]);
}

/// What a field tells its owner.
#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    Changed(SharedString),
    Submit(SharedString),
    Cancel,
    /// Up or Down with the cursor on the first or last line: history, list moves.
    Up,
    Down,
    Tab,
    Focus,
    Blur,
}

pub struct TextInput {
    focus: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    /// The rows on screen, and where each starts (byte offset): a long line takes several.
    lines: Vec<(usize, ShapedLine)>,
    bounds: Option<Bounds<Pixels>>,
    line_h: Pixels,
    selecting: bool,
    pub multiline: bool,
    pub error: Option<SharedString>,
    pub disabled: bool,
    pub mono: bool,
    /// A font of the caller's choice, in place of the theme's two.
    pub face: Option<SharedString>,
    pub size: f32,
    /// Shown only as dots.
    pub secret: bool,
    /// No frame and no fill: the field melts into the text around it (the agents' talk).
    pub bare: bool,
    /// A blinking block for the cursor instead of a bar.
    pub block_cursor: bool,
    blink_on: bool,
    blink: Option<gpui::Task<()>>,
    undo: Vec<(SharedString, Range<usize>)>,
    redo: Vec<(SharedString, Range<usize>)>,
    was_focused: bool,
}

impl EventEmitter<InputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextInput {
    pub fn new(cx: &mut Context<Self>, placeholder: impl Into<SharedString>) -> Self {
        Self {
            focus: cx.focus_handle(),
            content: SharedString::default(),
            placeholder: placeholder.into(),
            selected: 0..0,
            reversed: false,
            marked: None,
            lines: Vec::new(),
            bounds: None,
            line_h: px(18.),
            selecting: false,
            multiline: false,
            error: None,
            disabled: false,
            mono: true,
            face: None,
            bare: false,
            block_cursor: false,
            blink_on: true,
            blink: None,
            size: 13.0,
            secret: false,
            undo: Vec::new(),
            redo: Vec::new(),
            was_focused: false,
        }
    }

    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }
    pub fn sized(mut self, s: f32) -> Self {
        self.size = s;
        self
    }

    pub fn text(&self) -> SharedString {
        self.content.clone()
    }

    pub fn is_focused(&self, w: &Window) -> bool {
        self.focus.is_focused(w)
    }

    /// Replace everything (not undoable as typing; pushes one undo step).
    pub fn set_text(&mut self, s: impl Into<SharedString>, cx: &mut Context<Self>) {
        let s = s.into();
        if s == self.content {
            return;
        }
        self.push_undo();
        self.content = s;
        let n = self.content.len();
        self.selected = n..n;
        self.marked = None;
        cx.emit(InputEvent::Changed(self.content.clone()));
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set_text("", cx);
    }

    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        self.selected = 0..self.content.len();
        self.reversed = false;
        cx.notify();
    }

    pub fn insert(&mut self, s: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, s, w, cx);
    }

    pub fn placeholder(&mut self, s: impl Into<SharedString>) {
        self.placeholder = s.into();
    }

    fn push_undo(&mut self) {
        if self.undo.last().map(|u| &u.0) != Some(&self.content) {
            self.undo.push((self.content.clone(), self.selected.clone()));
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    fn cursor(&self) -> usize {
        if self.reversed { self.selected.start } else { self.selected.end }
    }

    fn move_to(&mut self, o: usize, cx: &mut Context<Self>) {
        self.selected = o..o;
        self.reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, o: usize, cx: &mut Context<Self>) {
        if self.reversed {
            self.selected.start = o
        } else {
            self.selected.end = o
        };
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        cx.notify();
    }

    fn prev_boundary(&self, o: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(i, _)| (i < o).then_some(i))
            .unwrap_or(0)
    }
    fn next_boundary(&self, o: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(i, _)| (i > o).then_some(i))
            .unwrap_or(self.content.len())
    }
    fn prev_word(&self, o: usize) -> usize {
        self.content
            .unicode_word_indices()
            .rev()
            .find_map(|(i, _)| (i < o).then_some(i))
            .unwrap_or(0)
    }
    fn next_word(&self, o: usize) -> usize {
        self.content
            .unicode_word_indices()
            .find_map(|(i, w)| (i + w.len() > o).then_some(i + w.len()))
            .unwrap_or(self.content.len())
    }
    fn line_start(&self, o: usize) -> usize {
        self.content[..o].rfind('\n').map_or(0, |i| i + 1)
    }
    fn line_end(&self, o: usize) -> usize {
        self.content[o..].find('\n').map_or(self.content.len(), |i| o + i)
    }

    fn on_backspace(&mut self, _: &Backspace, w: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.prev_boundary(self.cursor()), cx)
        }
        self.replace_text_in_range(None, "", w, cx)
    }
    fn on_delete(&mut self, _: &Delete, w: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.next_boundary(self.cursor()), cx)
        }
        self.replace_text_in_range(None, "", w, cx)
    }
    fn on_delete_word(&mut self, _: &DeleteWordLeft, w: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.prev_word(self.cursor()), cx)
        }
        self.replace_text_in_range(None, "", w, cx)
    }
    fn on_left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.move_to(self.prev_boundary(self.cursor()), cx)
        } else {
            self.move_to(self.selected.start, cx)
        }
    }
    fn on_right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.move_to(self.next_boundary(self.selected.end), cx)
        } else {
            self.move_to(self.selected.end, cx)
        }
    }
    fn on_word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.prev_word(self.cursor()), cx)
    }
    fn on_word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.next_word(self.cursor()), cx)
    }
    fn on_select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.prev_boundary(self.cursor()), cx)
    }
    fn on_select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor()), cx)
    }
    fn on_select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.prev_word(self.cursor()), cx)
    }
    fn on_select_word_right(
        &mut self,
        _: &SelectWordRight,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.next_word(self.cursor()), cx)
    }
    fn on_select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all_text(cx)
    }
    fn on_home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_start(self.cursor()), cx)
    }
    fn on_end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_end(self.cursor()), cx)
    }
    fn on_select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_start(self.cursor()), cx)
    }
    fn on_select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_end(self.cursor()), cx)
    }
    fn on_paste(&mut self, _: &Paste, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
            let text = if self.multiline { text } else { text.replace('\n', " ") };
            self.replace_text_in_range(None, &text, w, cx);
        }
    }
    fn on_copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() && !self.secret {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected.clone()].to_string(),
            ));
        }
    }
    fn on_cut(&mut self, _: &Cut, w: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() && !self.secret {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", w, cx)
        }
    }
    fn on_undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((s, r)) = self.undo.pop() {
            self.redo.push((self.content.clone(), self.selected.clone()));
            self.content = s;
            self.selected = r;
            cx.emit(InputEvent::Changed(self.content.clone()));
            cx.notify();
        }
    }
    fn on_redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((s, r)) = self.redo.pop() {
            self.undo.push((self.content.clone(), self.selected.clone()));
            self.content = s;
            self.selected = r;
            cx.emit(InputEvent::Changed(self.content.clone()));
            cx.notify();
        }
    }
    fn on_submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(InputEvent::Submit(self.content.clone()));
    }
    fn on_newline(&mut self, _: &Newline, w: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            self.replace_text_in_range(None, "\n", w, cx);
        } else {
            cx.emit(InputEvent::Submit(self.content.clone()));
        }
    }
    fn on_cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(InputEvent::Cancel);
    }
    fn on_up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        let (row, x) = self.pos_of(self.cursor());
        if row == 0 {
            cx.emit(InputEvent::Up);
        } else {
            self.move_to(self.index_in(row - 1, x), cx);
        }
    }
    fn on_down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        let (row, x) = self.pos_of(self.cursor());
        if row + 1 >= self.lines.len() {
            cx.emit(InputEvent::Down);
        } else {
            self.move_to(self.index_in(row + 1, x), cx);
        }
    }
    fn on_tab(&mut self, _: &Tab, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(InputEvent::Tab);
    }
    fn on_palette(&mut self, _: &ShowCharacterPalette, w: &mut Window, _: &mut Context<Self>) {
        w.show_character_palette();
    }

    fn index_at(&self, p: Point<Pixels>) -> usize {
        let Some(b) = self.bounds else { return 0 };
        if self.content.is_empty() || self.lines.is_empty() {
            return 0;
        }
        let row =
            (((p.y - b.top()) / self.line_h).floor().max(0.0) as usize).min(self.lines.len() - 1);
        self.index_in(row, p.x - b.left())
    }

    /// The byte offset in a row nearest to `x`.
    fn index_in(&self, row: usize, x: Pixels) -> usize {
        let Some((start, line)) = self.lines.get(row) else { return self.content.len() };
        let index = start + line.closest_index_for_x(x);
        // The end of a wrapped row is the start of the next one: stay before it, on this row.
        match self.lines.get(row + 1) {
            Some((next, _)) if index == *next => self.prev_boundary(index),
            Some(_) | None => index,
        }
    }

    fn on_mouse_down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        w.focus(&self.focus, cx);
        self.selecting = true;
        let i = self.index_at(e.position);
        if e.click_count >= 2 {
            self.selected = self.prev_word(i.min(self.content.len()).max(1).min(self.content.len()))
                ..self.next_word(i);
            if e.click_count >= 3 {
                self.selected = self.line_start(i)..self.line_end(i);
            }
            cx.notify();
        } else if e.modifiers.shift {
            self.select_to(i, cx)
        } else {
            self.move_to(i, cx)
        }
    }
    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }
    fn on_mouse_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.select_to(self.index_at(e.position), cx);
        }
    }

    fn off_from16(&self, o: usize) -> usize {
        let (mut u8o, mut u16c) = (0, 0);
        for ch in self.content.chars() {
            if u16c >= o {
                break;
            }
            u16c += ch.len_utf16();
            u8o += ch.len_utf8();
        }
        u8o
    }
    fn off_to16(&self, o: usize) -> usize {
        let (mut u16o, mut u8c) = (0, 0);
        for ch in self.content.chars() {
            if u8c >= o {
                break;
            }
            u8c += ch.len_utf8();
            u16o += ch.len_utf16();
        }
        u16o
    }
    fn range_to16(&self, r: &Range<usize>) -> Range<usize> {
        self.off_to16(r.start)..self.off_to16(r.end)
    }
    fn range_from16(&self, r: &Range<usize>) -> Range<usize> {
        self.off_from16(r.start)..self.off_from16(r.end)
    }

    /// The (row, x) of a byte offset in the last layout.
    fn pos_of(&self, o: usize) -> (usize, Pixels) {
        for (row, (start, line)) in self.lines.iter().enumerate().rev() {
            if o >= *start {
                return (row, line.x_for_index(o - start));
            }
        }
        (0, px(0.))
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        r16: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.range_from16(&r16);
        actual.replace(self.range_to16(&r));
        Some(self.content[r].to_string())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to16(&self.selected), reversed: self.reversed })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to16(r))
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }
    fn replace_text_in_range(
        &mut self,
        r16: Option<Range<usize>>,
        new: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        self.blink_on = true;
        let new = if self.multiline { new.to_string() } else { new.replace('\n', " ") };
        let r = r16
            .as_ref()
            .map(|r| self.range_from16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.push_undo();
        self.content = (self.content[0..r.start].to_owned() + &new + &self.content[r.end..]).into();
        self.selected = r.start + new.len()..r.start + new.len();
        self.reversed = false;
        self.marked.take();
        cx.emit(InputEvent::Changed(self.content.clone()));
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r16: Option<Range<usize>>,
        new: &str,
        sel16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = r16
            .as_ref()
            .map(|r| self.range_from16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.content = (self.content[0..r.start].to_owned() + new + &self.content[r.end..]).into();
        self.marked = (!new.is_empty()).then(|| r.start..r.start + new.len());
        self.selected = sel16
            .as_ref()
            .map(|s| self.range_from16(s))
            .map(|n| n.start + r.start..n.end + r.start)
            .unwrap_or_else(|| r.start + new.len()..r.start + new.len());
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        r16: Range<usize>,
        b: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = self.range_from16(&r16);
        let (row, x0) = self.pos_of(r.start);
        let (_, x1) = self.pos_of(r.end);
        let top = b.top() + self.line_h * row as f32;
        Some(Bounds::from_corners(
            point(b.left() + x0, top),
            point(b.left() + x1, top + self.line_h),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.off_to16(self.index_at(p)))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

fn family(input: &TextInput) -> SharedString {
    let own = if input.mono { MONO } else { t::COND };
    input.face.clone().unwrap_or(SharedString::new_static(own))
}

/// The rows of a text in a field this wide: byte ranges without the line breaks. `None`: no wrap.
fn rows(
    text: &str,
    family: &SharedString,
    size: Pixels,
    width: Option<Pixels>,
    w: &Window,
) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    let mut wrapper = w.text_system().line_wrapper(font(family.clone()), size);
    for line in text.split('\n') {
        let mut from = start;
        if let Some(width) = width {
            let fragments = [LineFragment::text(line)];
            for at in wrapper.wrap_line(&fragments, width, IndentAdjustment::NoIndent) {
                rows.push(from..start + at.ix);
                from = start + at.ix;
            }
        }
        rows.push(from..start + line.len());
        start += line.len() + 1;
    }
    rows
}

struct Prepaint {
    lines: Vec<(usize, ShapedLine)>,
    cursor: Option<Bounds<Pixels>>,
    selection: Vec<Bounds<Pixels>>,
    placeholder: Option<ShapedLine>,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let input = self.input.read(cx);
        let lh = px(input.size * t::scale() * 1.45);
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if !input.multiline {
            style.size.height = lh.into();
            return (w.request_layout(style, [], cx), ());
        }
        let (text, family, size) =
            (input.content.clone(), family(input), px(input.size * t::scale()));
        let layout = w.request_measured_layout(style, move |known, space, w, _| {
            let width = known.width.or(match space.width {
                AvailableSpace::Definite(width) => Some(width),
                AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
            });
            let count = rows(&text, &family, size, width, w).len();
            gpui::size(width.unwrap_or_default(), lh * count as f32)
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let input = self.input.read(cx);
        let fam = family(input);
        let sz = px(input.size * t::scale());
        let lh = px(input.size * t::scale() * 1.45);
        let color = if input.disabled { t::text_a(0.35) } else { t::text_a(0.92) };
        let shown: String = if input.secret {
            "•".repeat(input.content.chars().count())
        } else {
            input.content.to_string()
        };
        let mut lines = Vec::new();
        for row in rows(&shown, &fam, sz, input.multiline.then_some(b.size.width), w) {
            let (start, l) = (row.start, &shown[row]);
            let mut run = TextRun {
                len: l.len(),
                font: font(fam.clone()),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let mut runs = vec![run.clone()];
            // The part of the marked text on this row: a wrap may cut it.
            let marked = input.marked.as_ref().map(|m| {
                (m.start.clamp(start, start + l.len()), m.end.clamp(start, start + l.len()))
            });
            if let Some((a, z)) = marked.filter(|(a, z)| a < z) {
                let (a, z) = (a - start, z - start);
                run.len = a;
                runs = vec![
                    run.clone(),
                    TextRun {
                        len: z - a,
                        underline: Some(UnderlineStyle {
                            color: Some(color),
                            thickness: px(1.),
                            wavy: false,
                        }),
                        ..run.clone()
                    },
                    TextRun { len: l.len() - z, ..run },
                ]
                .into_iter()
                .filter(|r| r.len > 0)
                .collect();
            }
            let shaped =
                w.text_system().shape_line(SharedString::from(l.to_string()), sz, &runs, None);
            lines.push((start, shaped));
        }
        let placeholder = input.content.is_empty().then(|| {
            let run = TextRun {
                len: input.placeholder.len(),
                font: font(fam.clone()),
                color: t::text_a(0.3),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            w.text_system().shape_line(input.placeholder.clone(), sz, &[run], None)
        });
        // Positions use the shaped lines just built.
        let pos = |o: usize| -> (usize, Pixels) {
            for (row, (s, l)) in lines.iter().enumerate().rev() {
                if o >= *s {
                    return (row, l.x_for_index(o - s));
                }
            }
            (0, px(0.))
        };
        let mut selection = Vec::new();
        let cursor = if input.selected.is_empty() {
            let (row, x) = pos(input.cursor());
            let wide =
                if input.block_cursor { px(input.size * t::scale() * 0.62) } else { px(1.5) };
            Some(Bounds::new(
                point(b.left() + x, b.top() + lh * row as f32 + px(1.)),
                size(wide, lh - px(2.)),
            ))
        } else {
            let (r0, x0) = pos(input.selected.start);
            let (r1, x1) = pos(input.selected.end);
            for row in r0..=r1 {
                let xa = if row == r0 { x0 } else { px(0.) };
                let xb = if row == r1 { x1 } else { lines[row].1.width + px(4.) };
                selection.push(Bounds::from_corners(
                    point(b.left() + xa, b.top() + lh * row as f32),
                    point(b.left() + xb, b.top() + lh * (row + 1) as f32),
                ));
            }
            None
        };
        Prepaint { lines, cursor, selection, placeholder }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        p: &mut Prepaint,
        w: &mut Window,
        cx: &mut App,
    ) {
        let (focus, size_, block, blink_on) = {
            let i = self.input.read(cx);
            (i.focus.clone(), i.size, i.block_cursor, i.blink_on)
        };
        let lh = px(size_ * t::scale() * 1.45);
        w.handle_input(&focus, ElementInputHandler::new(b, self.input.clone()), cx);
        for s in &p.selection {
            w.paint_quad(fill(*s, t::c(0.32)));
        }
        if let Some(ph) = p.placeholder.take() {
            let _ = ph.paint(b.origin, lh, gpui::TextAlign::Left, None, w, cx);
        }
        for (row, (_, line)) in p.lines.iter().enumerate() {
            let _ = line.paint(
                point(b.left(), b.top() + lh * row as f32),
                lh,
                gpui::TextAlign::Left,
                None,
                w,
                cx,
            );
        }
        if focus.is_focused(w)
            && let Some(c) = p.cursor
        {
            if !block {
                w.paint_quad(fill(c, t::acc_hi()));
            } else if blink_on {
                w.paint_quad(fill(c, t::alpha(t::acc_hi(), 0.7)));
            }
        }
        let lines = std::mem::take(&mut p.lines);
        self.input.update(cx, |i, _| {
            i.lines = lines;
            i.bounds = Some(b);
            i.line_h = lh;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(w);
        if focused != self.was_focused {
            self.was_focused = focused;
            cx.emit(if focused { InputEvent::Focus } else { InputEvent::Blur });
        }
        let border: Hsla = if self.error.is_some() {
            t::alert()
        } else if focused {
            t::c(0.7)
        } else {
            t::c(0.22)
        };
        // The block blinks while the field has the focus.
        if self.block_cursor && focused && self.blink.is_none() {
            self.blink = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(530)).await;
                    let alive = this.update(cx, |i, cx| {
                        i.blink_on = !i.blink_on;
                        cx.notify();
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            }));
        } else if !focused && self.blink.is_some() {
            self.blink = None;
            self.blink_on = true;
        }
        let bare = self.bare;
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(
                div()
                    .key_context(CTX)
                    .track_focus(&self.focus)
                    .cursor(CursorStyle::IBeam)
                    .on_action(cx.listener(Self::on_backspace))
                    .on_action(cx.listener(Self::on_delete))
                    .on_action(cx.listener(Self::on_delete_word))
                    .on_action(cx.listener(Self::on_left))
                    .on_action(cx.listener(Self::on_right))
                    .on_action(cx.listener(Self::on_word_left))
                    .on_action(cx.listener(Self::on_word_right))
                    .on_action(cx.listener(Self::on_select_left))
                    .on_action(cx.listener(Self::on_select_right))
                    .on_action(cx.listener(Self::on_select_word_left))
                    .on_action(cx.listener(Self::on_select_word_right))
                    .on_action(cx.listener(Self::on_select_all))
                    .on_action(cx.listener(Self::on_home))
                    .on_action(cx.listener(Self::on_end))
                    .on_action(cx.listener(Self::on_select_home))
                    .on_action(cx.listener(Self::on_select_end))
                    .on_action(cx.listener(Self::on_paste))
                    .on_action(cx.listener(Self::on_copy))
                    .on_action(cx.listener(Self::on_cut))
                    .on_action(cx.listener(Self::on_undo))
                    .on_action(cx.listener(Self::on_redo))
                    .on_action(cx.listener(Self::on_submit))
                    .on_action(cx.listener(Self::on_newline))
                    .on_action(cx.listener(Self::on_cancel))
                    .on_action(cx.listener(Self::on_up))
                    .on_action(cx.listener(Self::on_down))
                    .on_action(cx.listener(Self::on_tab))
                    .on_action(cx.listener(Self::on_palette))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
                    .on_mouse_move(cx.listener(Self::on_mouse_move))
                    .w_full()
                    .when(!bare, |d| {
                        d.px(px(8.))
                            .py(px(5.))
                            .bg(if self.disabled { t::c(0.02) } else { t::alpha(t::bg0(), 0.6) })
                            .border_1()
                            .border_color(border)
                            .when(!self.disabled, |d| d.hover(|s| s.border_color(t::c(0.45))))
                    })
                    .child(TextElement { input: cx.entity() }),
            )
            .children(self.error.clone().map(|e| t::cap(e, 9.0, t::alert()).pt(px(3.))))
    }
}
