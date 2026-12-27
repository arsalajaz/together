//! A one-line text field with a cursor, selection, clipboard and input methods.
//!
//! GPUI has no text field of its own. This one is adapted from its `input` example
//! (Copyright Zed Industries, Inc., Apache License 2.0), with scrolling, words, a length limit,
//! events and Vibe's colours added.

use crate::clipboard;
use crate::theme::{Theme, theme};
use gpui::{
    App, Bounds, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine,
    SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, actions, fill, point,
    prelude::*, px, relative, size,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        DeleteWord,
        Left,
        Right,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectAll,
        SelectHome,
        SelectEnd,
        Home,
        End,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        Submit,
    ]
);

const CONTEXT: Option<&str> = Some("TextInput");

/// A shortcut with ⌘ on macOS and Ctrl elsewhere.
macro_rules! primary {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}

/// Must run once before the first field is shown.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, CONTEXT),
        KeyBinding::new("shift-backspace", Backspace, CONTEXT),
        KeyBinding::new("delete", Delete, CONTEXT),
        KeyBinding::new("left", Left, CONTEXT),
        KeyBinding::new("right", Right, CONTEXT),
        KeyBinding::new("shift-left", SelectLeft, CONTEXT),
        KeyBinding::new("shift-right", SelectRight, CONTEXT),
        KeyBinding::new("home", Home, CONTEXT),
        KeyBinding::new("end", End, CONTEXT),
        KeyBinding::new("shift-home", SelectHome, CONTEXT),
        KeyBinding::new("shift-end", SelectEnd, CONTEXT),
        KeyBinding::new(primary!("a"), SelectAll, CONTEXT),
        KeyBinding::new(primary!("v"), Paste, CONTEXT),
        KeyBinding::new(primary!("c"), Copy, CONTEXT),
        KeyBinding::new(primary!("x"), Cut, CONTEXT),
        KeyBinding::new("enter", Submit, CONTEXT),
    ]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-left", Home, CONTEXT),
        KeyBinding::new("cmd-right", End, CONTEXT),
        KeyBinding::new("cmd-shift-left", SelectHome, CONTEXT),
        KeyBinding::new("cmd-shift-right", SelectEnd, CONTEXT),
        KeyBinding::new("alt-left", WordLeft, CONTEXT),
        KeyBinding::new("alt-right", WordRight, CONTEXT),
        KeyBinding::new("alt-shift-left", SelectWordLeft, CONTEXT),
        KeyBinding::new("alt-shift-right", SelectWordRight, CONTEXT),
        KeyBinding::new("alt-backspace", DeleteWord, CONTEXT),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, CONTEXT),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-left", WordLeft, CONTEXT),
        KeyBinding::new("ctrl-right", WordRight, CONTEXT),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, CONTEXT),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, CONTEXT),
        KeyBinding::new("ctrl-backspace", DeleteWord, CONTEXT),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextInputEvent {
    Changed,
    /// Enter, unless an input method used it to accept a suggestion.
    Submitted,
}

pub struct TextInput {
    focus: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    label: SharedString,
    /// In UTF-16 units, as the server and the web app count.
    limit: usize,
    selected: Range<usize>,
    reversed: bool,
    /// Text an input method has not finished yet.
    marked: Option<Range<usize>>,
    layout: Option<ShapedLine>,
    bounds: Option<Bounds<Pixels>>,
    /// How far the text is moved to the left to keep the cursor in view.
    scroll: Pixels,
    selecting: bool,
    /// For reading and copying only.
    fixed: bool,
    had_focus: bool,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl TextInput {
    pub fn new(
        placeholder: impl Into<SharedString>,
        label: impl Into<SharedString>,
        limit: usize,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            content: SharedString::default(),
            placeholder: placeholder.into(),
            label: label.into(),
            limit,
            selected: 0..0,
            reversed: false,
            marked: None,
            layout: None,
            bounds: None,
            scroll: px(0.0),
            selecting: false,
            fixed: false,
            had_focus: false,
        }
    }

    /// A text to copy, which cannot be changed. All of it is selected as soon as it has the
    /// keyboard.
    pub fn fixed(
        text: impl Into<SharedString>,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = text.into();
        Self {
            limit: text.len(),
            content: text,
            fixed: true,
            ..Self::new("", label, 0, cx)
        }
    }

    /// With the cursor at the end that can be read: the beginning of a fixed text.
    pub fn select_everything(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.selected = 0..self.content.len();
        self.reversed = self.fixed;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.content = text.into();
        self.selected = self.content.len()..self.content.len();
        self.reversed = false;
        self.marked = None;
        self.scroll = px(0.0);
        cx.notify();
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        if self.marked.is_none() {
            cx.emit(TextInputEvent::Submitted);
        }
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.selected.is_empty() {
            self.character_before(self.cursor())
        } else {
            self.selected.start
        };
        self.move_to(target, window, cx);
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.selected.is_empty() {
            self.character_after(self.cursor())
        } else {
            self.selected.end
        };
        self.move_to(target, window, cx);
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.word_before(self.cursor()), window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.word_after(self.cursor()), window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.character_before(self.cursor()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.character_after(self.cursor()), window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.word_before(self.cursor()), window, cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.word_after(self.cursor()), window, cx);
    }

    fn select_home(&mut self, _: &SelectHome, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(0, window, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.content.len(), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.select_everything(window, cx);
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        self.erase_to(self.character_before(self.cursor()), window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        self.erase_to(self.character_after(self.cursor()), window, cx);
    }

    fn delete_word(&mut self, _: &DeleteWord, window: &mut Window, cx: &mut Context<Self>) {
        self.erase_to(self.word_before(self.cursor()), window, cx);
    }

    /// Removes the selection, or without one everything up to `offset`.
    fn erase_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(offset, window, cx);
        }
        if !self.selected.is_empty() {
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.fixed && !self.focus.is_focused(window) {
            window.focus(&self.focus, cx); // Selects it.
            return;
        }
        window.focus(&self.focus, cx);
        let offset = self.offset_at(event.position);
        match event.click_count {
            0 | 1 => {
                self.selecting = true;
                if event.modifiers.shift {
                    self.select_to(offset, window, cx);
                } else {
                    self.move_to(offset, window, cx);
                }
            }
            2 => {
                self.move_to(self.word_before(offset), window, cx);
                self.select_to(self.word_after(offset), window, cx);
            }
            _ => self.select_all(&SelectAll, window, cx),
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selecting {
            self.select_to(self.offset_at(event.position), window, cx);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = clipboard::paste(cx) {
            let line = text.trim().replace(['\n', '\r'], " ");
            self.replace_text_in_range(None, &line, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            clipboard::copy(&self.content[self.selected.clone()], cx);
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            self.copy(&Copy, window, cx);
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    fn offset_at(&self, position: Point<Pixels>) -> usize {
        match (&self.bounds, &self.layout) {
            (Some(bounds), Some(line)) if !self.content.is_empty() => {
                line.closest_index_for_x(position.x - bounds.left() + self.scroll)
            }
            _ => 0,
        }
    }

    fn to_utf8(&self, utf16: usize) -> usize {
        let mut seen = 0;
        for (offset, character) in self.content.char_indices() {
            if seen >= utf16 {
                return offset;
            }
            seen += character.len_utf16();
        }
        self.content.len()
    }

    fn to_utf16(&self, utf8: usize) -> usize {
        let before = self.content.char_indices().take_while(|(at, _)| *at < utf8);
        before.map(|(_, character)| character.len_utf16()).sum()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.to_utf16(range.start)..self.to_utf16(range.end)
    }

    fn range_to_utf8(&self, range: &Range<usize>) -> Range<usize> {
        self.to_utf8(range.start)..self.to_utf8(range.end)
    }

    fn character_before(&self, offset: usize) -> usize {
        let starts = self.content.grapheme_indices(true).rev();
        starts
            .map(|(at, _)| at)
            .find(|at| *at < offset)
            .unwrap_or(0)
    }

    fn character_after(&self, offset: usize) -> usize {
        let mut starts = self.content.grapheme_indices(true).map(|(at, _)| at);
        starts.find(|at| *at > offset).unwrap_or(self.content.len())
    }

    fn word_before(&self, offset: usize) -> usize {
        let words = self.content.unicode_word_indices().rev();
        words.map(|(at, _)| at).find(|at| *at < offset).unwrap_or(0)
    }

    fn word_after(&self, offset: usize) -> usize {
        let mut ends = self.content.unicode_word_indices();
        ends.find_map(|(at, word)| (at + word.len() > offset).then_some(at + word.len()))
            .unwrap_or(self.content.len())
    }

    /// Puts `text` in place of a range, as much of it as the limit allows. Returns how many
    /// bytes were inserted.
    fn replace(&mut self, range: Range<usize>, text: &str) -> usize {
        debug_assert!(!self.fixed);
        let kept = self.content[..range.start].encode_utf16().count()
            + self.content[range.end..].encode_utf16().count();
        let mut room = self.limit.saturating_sub(kept);
        let mut length = 0;
        for character in text.graphemes(true) {
            let units = character.encode_utf16().count();
            if units > room {
                break;
            }
            room -= units;
            length += character.len();
        }
        let content = [
            &self.content[..range.start],
            &text[..length],
            &self.content[range.end..],
        ];
        self.content = content.concat().into();
        length
    }

    fn target(&self, range_utf16: Option<Range<usize>>) -> Range<usize> {
        range_utf16
            .map(|range| self.range_to_utf8(&range))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selected.clone())
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_to_utf8(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected),
            reversed: self.reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = self.range_to_utf8(&range_utf16);
        self.reversed = false;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.fixed {
            return;
        }
        let range = self.target(range_utf16);
        let start = range.start;
        let end = start + self.replace(range, text);
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        selected_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.fixed {
            return;
        }
        let range = self.target(range_utf16);
        let start = range.start;
        let end = start + self.replace(range, text);
        self.marked = (end > start).then_some(start..end);
        // The selection is given relative to the inserted text.
        let (from, to) = (self.to_utf16(start), self.to_utf16(end));
        self.selected = selected_utf16
            .map(|range| (from + range.start).min(to)..(from + range.end).min(to))
            .map_or(end..end, |range| self.range_to_utf8(&range));
        self.reversed = false;
        window.notify_text_input_changed(&self.focus);
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let range = self.range_to_utf8(&range_utf16);
        let x = |offset| bounds.left() + layout.x_for_index(offset) - self.scroll;
        Some(Bounds::from_corners(
            point(x(range.start), bounds.top()),
            point(x(range.end), bounds.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        let bounds = self.bounds_for_range(range_utf16, bounds, window, cx);
        bounds.into_iter().collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.bounds?.localize(&point)?;
        Some(self.to_utf16(self.offset_at(point)))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct Prepared {
    line: ShapedLine,
    cursor: PaintQuad,
    selection: Option<PaintQuad>,
    scroll: Pixels,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepared;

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
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepared {
        let theme = theme(cx);
        let input = self.input.read(cx);
        let style = window.text_style();
        let (text, color) = if input.content.is_empty() {
            (input.placeholder.clone(), theme.muted.into())
        } else {
            (input.content.clone(), style.color)
        };
        let run = |len: usize, marked: bool| TextRun {
            len,
            font: style.font(),
            color,
            background_color: None,
            underline: marked.then_some(UnderlineStyle {
                color: Some(color),
                thickness: px(1.0),
                wavy: false,
            }),
            strikethrough: None,
        };
        let marked = input.marked.clone().unwrap_or(0..0);
        let mut runs = vec![
            run(marked.start, false),
            run(marked.len(), true),
            run(text.len() - marked.end, false),
        ];
        runs.retain(|run| run.len > 0);
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        let cursor_width = px(2.0);
        let cursor_x = line.x_for_index(input.cursor());
        let width = bounds.size.width - cursor_width;
        let text_width = if input.content.is_empty() {
            px(0.0)
        } else {
            line.width()
        };
        let scroll = input
            .scroll
            .min(cursor_x)
            .max(cursor_x - width)
            .min((text_width - width).max(px(0.0)));
        let x = |offset| bounds.left() + line.x_for_index(offset) - scroll;
        let selection = (!input.selected.is_empty()).then(|| {
            fill(
                Bounds::from_corners(
                    point(x(input.selected.start), bounds.top()),
                    point(x(input.selected.end), bounds.bottom()),
                ),
                Theme::faded(theme.accent, 0.3),
            )
        });
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + cursor_x - scroll, bounds.top()),
                size(cursor_width, bounds.size.height),
            ),
            theme.accent,
        );
        Prepared {
            line,
            cursor,
            selection,
            scroll,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        prepared: &mut Prepared,
        window: &mut Window,
        cx: &mut App,
    ) {
        let input = self.input.read(cx);
        let (focus, fixed) = (input.focus.clone(), input.fixed);
        if !fixed {
            let handler = ElementInputHandler::new(bounds, self.input.clone());
            window.handle_input(&focus, handler, cx);
        }
        let focused = focus.is_focused(window);
        let mask = Some(gpui::ContentMask { bounds });
        window.with_content_mask(mask, |window| {
            match prepared.selection.take() {
                Some(selection) if focused => window.paint_quad(selection),
                _ => {}
            }
            let origin = point(bounds.left() - prepared.scroll, bounds.top());
            let height = window.line_height();
            let align = gpui::TextAlign::Left;
            // Fails only when a glyph cannot be drawn: better a gap than no field at all.
            let _ = prepared.line.paint(origin, height, align, None, window, cx);
            if focused && !fixed {
                window.paint_quad(prepared.cursor.clone());
            }
        });
        self.input.update(cx, |input, _| {
            input.layout = Some(prepared.line.clone());
            input.bounds = Some(bounds);
            input.scroll = prepared.scroll;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_focus = self.focus.is_focused(window);
        if self.fixed && has_focus && !self.had_focus {
            self.selected = 0..self.content.len();
            self.reversed = true;
        }
        self.had_focus = has_focus;
        gpui::div()
            .id("text-input")
            .role(gpui::Role::TextInput)
            .aria_label(self.label.clone())
            .aria_placeholder(self.placeholder.clone())
            .aria_value(self.content.clone())
            .key_context("TextInput")
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextElement { input: cx.entity() })
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    fn open(text: &str, limit: usize, cx: &mut TestAppContext) -> gpui::WindowHandle<TextInput> {
        cx.update(|cx| cx.set_global(Theme::light()));
        let text = text.to_string();
        cx.add_window(move |_, cx| {
            let mut input = TextInput::new("", "Test", limit, cx);
            input.set_text(text, cx);
            input
        })
    }

    /// GPUI only finds a mistake in a shortcut when it is registered.
    #[gpui::test]
    fn every_shortcut_is_valid(cx: &mut TestAppContext) {
        cx.update(bind_keys);
    }

    #[gpui::test]
    fn the_system_counts_in_utf16(cx: &mut TestAppContext) {
        open("e🙂漢", 100, cx)
            .update(cx, |input, window, cx| {
                assert_eq!(input.text_length_utf16(window, cx), Some(4));
                input.set_selected_text_range(1..3, window, cx);
                assert_eq!(input.selected, 1..5);
                input.set_selected_text_range(3..99, window, cx);
                assert_eq!(input.selected, 5..8);
            })
            .unwrap();
    }

    #[gpui::test]
    fn unfinished_text_of_an_input_method_is_replaced(cx: &mut TestAppContext) {
        open("AZ", 100, cx)
            .update(cx, |input, window, cx| {
                input.replace_and_mark_text_in_range(Some(1..1), "é🙂", Some(1..3), window, cx);
                assert_eq!((input.text(), &input.marked), ("Aé🙂Z", &Some(1..7)));
                assert_eq!(input.selected, 3..7);
                input.replace_text_in_range(None, "漢", window, cx);
                assert_eq!((input.text(), &input.marked), ("A漢Z", &None));
                assert_eq!(input.selected, 4..4);
            })
            .unwrap();
    }

    #[gpui::test]
    fn the_limit_never_cuts_a_character_in_half(cx: &mut TestAppContext) {
        open("abc", 6, cx)
            .update(cx, |input, window, cx| {
                input.replace_text_in_range(None, "🙂🙂🙂", window, cx);
                assert_eq!(input.text(), "abc🙂");
                input.select_all(&SelectAll, window, cx);
                input.replace_text_in_range(None, "123456789", window, cx);
                assert_eq!(input.text(), "123456");
            })
            .unwrap();
    }

    #[gpui::test]
    fn a_fixed_text_can_be_copied_and_not_changed(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(Theme::light()));
        cx.add_window(|_, cx| TextInput::fixed("https://vibe.test/room/1", "Link", cx))
            .update(cx, |input, window, cx| {
                input.select_everything(window, cx);
                input.cut(&Cut, window, cx);
                input.paste(&Paste, window, cx);
                input.backspace(&Backspace, window, cx);
                input.replace_and_mark_text_in_range(None, "é", None, window, cx);
                assert_eq!(input.text(), "https://vibe.test/room/1");
                let copied = clipboard::paste(cx);
                assert_eq!(copied.as_deref(), Some("https://vibe.test/room/1"));
            })
            .unwrap();
    }

    #[gpui::test]
    fn words_characters_and_selection(cx: &mut TestAppContext) {
        open("hello big world", 100, cx)
            .update(cx, |input, window, cx| {
                input.word_left(&WordLeft, window, cx);
                assert_eq!(input.selected, 10..10);
                input.delete_word(&DeleteWord, window, cx);
                assert_eq!(input.text(), "hello world");
                input.select_word_left(&SelectWordLeft, window, cx);
                assert_eq!((input.selected.clone(), input.reversed), (0..6, true));
                input.select_right(&SelectRight, window, cx);
                assert_eq!(input.selected, 1..6);
                input.backspace(&Backspace, window, cx);
                assert_eq!(input.text(), "hworld");
                input.end(&End, window, cx);
                input.backspace(&Backspace, window, cx);
                assert_eq!(input.text(), "hworl");
            })
            .unwrap();
    }
}
