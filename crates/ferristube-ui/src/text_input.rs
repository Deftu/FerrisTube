// Adapted from GPUI's text input example (Apache-2.0). See THIRD-PARTY.md.

use std::ops::Range;
use std::panic::Location;

use ferristube_gpui_sys::SYSTEM;
use gpui::prelude::*;
use gpui::{
    Action, App, AvailableSpace, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, Font, Global, GlobalElementId, Hsla, InspectorElementId,
    KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    SharedString, Style, TextInputConfiguration, TextRun, TextStyle, UTF16Selection, UnderlineStyle, Window, actions,
    anchored, black, deferred, div, fill, is_right_to_left, point, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::icons::Icon;
use crate::text_lines::{TextLines, TextLook};
use crate::theme::Theme;

const CONTEXT: &str = "TextInput";
// Text with several lines has more keys.
const LINES_CONTEXT: &str = "TextInput lines";
const LINES_KEYS: &str = "TextInput && lines";
const CURSOR_WIDTH: Pixels = px(1.0);
const DOT: &str = "•";

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Top,
        Bottom,
        SelectTop,
        SelectBottom,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        BackspaceWord,
        DeleteWord,
        NewLine,
        Paste,
        Cut,
        Copy,
        CloseMenu
    ]
);

struct KeysBound;

impl Global for KeysBound {}

pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<TextLines>,
    last_bounds: Option<Bounds<Pixels>>,
    // How far the text has moved to the left to keep the cursor in sight.
    scroll: Pixels,
    is_selecting: bool,
    has_lines: bool,
    // Shows dots, and never hands out its text.
    is_hidden: bool,
    // Where the cursor wants to be while it moves up and down through shorter lines.
    column: Option<Pixels>,
    menu: Option<Menu>,
    keyboard: TextInputConfiguration,
}

struct Menu {
    position: Point<Pixels>,
    can_paste: bool,
    // Leaves out what does nothing now.
    is_short: bool,
}

// Only for what the person does, not for `set_text`.
pub struct Edited;

impl EventEmitter<Edited> for TextInput {}

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        Self {
            focus_handle: cx.focus_handle(),
            content: "".into(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            scroll: px(0.0),
            is_selecting: false,
            has_lines: false,
            is_hidden: false,
            column: None,
            menu: None,
            keyboard: TextInputConfiguration::default(),
        }
    }

    // As tall as its text, which wraps and can have line breaks.
    pub fn with_lines(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self { has_lines: true, ..Self::new(placeholder, cx) }
    }

    pub fn hidden(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self { is_hidden: true, ..Self::new(placeholder, cx) }
    }

    // What a keyboard on the screen offers for it.
    pub fn with_keyboard(self, keyboard: TextInputConfiguration) -> Self {
        Self { keyboard, ..self }
    }

    pub fn text(&self) -> &SharedString {
        &self.content
    }

    pub fn is_menu_open(&self) -> bool {
        self.menu.is_some()
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        let placeholder = placeholder.into();
        if self.placeholder != placeholder {
            self.placeholder = placeholder;
            cx.notify();
        }
    }

    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.content = text.into();
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        self.column = None;
        self.menu = None;
        cx.notify();
    }

    fn open_menu(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.prevent_default();
        let can_paste = cx.read_from_clipboard().and_then(|item| item.text()).is_some_and(|text| !text.is_empty());
        self.show_menu(Menu { position: event.position, can_paste, is_short: false }, window, cx);
    }

    // For a finger that stays on the text. Whether there is something to paste shows once it's pressed: phones tell people
    // about every look at the clipboard.
    pub fn open_touch_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_menu(Menu { position, can_paste: true, is_short: true }, window, cx);
    }

    fn show_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        let index = self.index_for_mouse_position(menu.position);
        if !(self.selected_range.start..=self.selected_range.end).contains(&index) {
            self.move_to(index, window, cx);
        }
        self.menu = Some(menu);
        cx.notify();
    }

    fn close_menu(&mut self, _: &CloseMenu, _: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    fn render_menu(&self, menu: &Menu, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.global::<Theme>();
        let has_selection = !self.selected_range.is_empty();
        let can_copy = has_selection && !self.is_hidden;
        let has_more = self.selected_range != (0..self.content.len());
        let entries: [(Icon, &str, bool, Box<dyn Action>); 5] = [
            (Icon::Cut, "Cut", can_copy, Box::new(Cut)),
            (Icon::Copy, "Copy", can_copy, Box::new(Copy)),
            (Icon::Paste, "Paste", menu.can_paste, Box::new(Paste)),
            (Icon::Delete, "Delete", has_selection, Box::new(Delete)),
            (Icon::SelectAll, "Select all", has_more, Box::new(SelectAll)),
        ];
        let hover = theme.chip;
        let shown = entries.into_iter().filter(|(_, _, is_enabled, _)| *is_enabled || !menu.is_short);
        let entries = shown.enumerate().map(|(index, (icon, label, is_enabled, action))| {
            let color = if is_enabled { theme.text } else { theme.text_secondary };
            let entry = div().id(index).h(px(36.0)).px_4().flex().items_center().gap_4().text_color(color);
            let entry = entry.child(icon.view(24.0, color)).child(label);
            if !is_enabled {
                return entry.opacity(0.5);
            }
            entry.cursor_pointer().hover(move |style| style.bg(hover)).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.menu = None;
                    window.dispatch_action(action.boxed_clone(), cx);
                    cx.notify();
                },
            ))
        });
        let list = div()
            .id("text-menu")
            .occlude()
            .cursor_default()
            .min_w(px(200.0))
            .py_2()
            .rounded(px(12.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.outline)
            .shadow_lg()
            .text_size(px(14.0))
            // The text would lose the focus.
            .on_any_mouse_down(|_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }))
            .children(entries);
        deferred(anchored().position(menu.position).snap_to_window_with_margin(px(8.0)).child(list)).with_priority(1)
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        self.step(!self.is_rtl_here(), window, cx);
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        self.step(self.is_rtl_here(), window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.boundary(!self.is_rtl_here()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.boundary(self.is_rtl_here()), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    // For a field that shows what was typed the last time, which the next letter replaces.
    pub fn select_everything(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    fn row_around_cursor(&self) -> Range<usize> {
        let layout = self.last_layout.as_ref().filter(|_| self.has_lines);
        layout.map_or(0..self.content.len(), |layout| layout.row_around(self.cursor_offset()))
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.row_around_cursor().start, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.row_around_cursor().end, window, cx);
    }

    fn select_home(&mut self, _: &SelectHome, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.row_around_cursor().start, window, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.row_around_cursor().end, window, cx);
    }

    fn top(&mut self, _: &Top, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn bottom(&mut self, _: &Bottom, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn select_top(&mut self, _: &SelectTop, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(0, window, cx);
    }

    fn select_bottom(&mut self, _: &SelectBottom, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.content.len(), window, cx);
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.word(!self.is_rtl_here()), window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.word(self.is_rtl_here()), window, cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.word(!self.is_rtl_here()), window, cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.word(self.is_rtl_here()), window, cx);
    }

    fn backspace_word(&mut self, _: &BackspaceWord, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_word(self.cursor_offset()), window, cx);
        }
        self.backspace(&Backspace, window, cx);
    }

    fn delete_word(&mut self, _: &DeleteWord, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_word(self.cursor_offset()), window, cx);
        }
        self.delete(&Delete, window, cx);
    }

    fn new_line(&mut self, _: &NewLine, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "\n", window, cx);
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        self.move_rows(-1, false, window, cx);
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        self.move_rows(1, false, window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_rows(-1, true, window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_rows(1, true, window, cx);
    }

    fn move_rows(&mut self, step: isize, selects: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(layout) = &self.last_layout else { return };
        let cursor = self.cursor_offset();
        let column = self.column.unwrap_or_else(|| layout.position(cursor).x);
        // Until the next frame the layout can still be that of a longer text.
        let offset = layout.index_in_row_from(cursor, step, column).min(self.content.len());
        if selects {
            self.select_to(offset, window, cx);
        } else {
            self.move_to(offset, window, cx);
        }
        self.column = Some(column);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                window.play_system_bell();
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                window.play_system_bell();
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.is_selecting = true;
        // A page gives the keys to the player with every click.
        window.focus(&self.focus_handle, cx);
        window.request_virtual_keyboard();

        if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), window, cx)
        }
        if self.has_lines && event.click_count == 2 {
            let word = self.word_around(self.cursor_offset());
            self.move_to(word.start, window, cx);
            self.select_to(word.end, window, cx);
            self.is_selecting = false;
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = if self.has_lines { text.replace("\r\n", "\n") } else { text.replace('\n', " ") };
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.is_hidden {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.is_hidden {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.column = None;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed { self.selected_range.start } else { self.selected_range.end }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }

        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref()) else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        self.offset_from_shown(line.index_at(position - bounds.origin)).min(self.content.len())
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.column = None;
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn shown_text(&self) -> SharedString {
        if self.is_hidden { DOT.repeat(self.content.graphemes(true).count()).into() } else { self.content.clone() }
    }

    // A dot can take more or less bytes than what it stands for.
    fn offset_to_shown(&self, offset: usize) -> usize {
        if !self.is_hidden {
            return offset;
        }
        self.content.grapheme_indices(true).take_while(|(start, _)| *start < offset).count() * DOT.len()
    }

    fn offset_from_shown(&self, offset: usize) -> usize {
        if !self.is_hidden {
            return offset;
        }
        self.content.grapheme_indices(true).nth(offset / DOT.len()).map_or(self.content.len(), |(start, _)| start)
    }

    fn range_to_shown(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_shown(range.start)..self.offset_to_shown(range.end)
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    // Whether the line with the cursor is read from right to left, where the left arrow goes on in the text.
    fn is_rtl_here(&self) -> bool {
        let at = self.cursor_offset();
        let start = self.content[..at].rfind('\n').map_or(0, |end| end + 1);
        let end = self.content[at..].find('\n').map_or(self.content.len(), |end| at + end);
        is_right_to_left(&self.content[start..end])
    }

    // To the character before the cursor or after it, or to that end of what is selected.
    fn step(&mut self, is_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let to = match self.selected_range.is_empty() {
            true => self.boundary(is_back),
            false if is_back => self.selected_range.start,
            false => self.selected_range.end,
        };
        self.move_to(to, window, cx);
    }

    fn boundary(&self, is_back: bool) -> usize {
        let at = self.cursor_offset();
        if is_back { self.previous_boundary(at) } else { self.next_boundary(at) }
    }

    fn word(&self, is_back: bool) -> usize {
        let at = self.cursor_offset();
        if is_back { self.previous_word(at) } else { self.next_word(at) }
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content.grapheme_indices(true).rev().find_map(|(idx, _)| (idx < offset).then_some(idx)).unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    fn previous_word(&self, offset: usize) -> usize {
        let words = self.content[..offset].split_word_bound_indices();
        words.rev().find_map(|(start, word)| (!word.trim().is_empty()).then_some(start)).unwrap_or(0)
    }

    fn next_word(&self, offset: usize) -> usize {
        let words = self.content[offset..].split_word_bound_indices().skip(1);
        let next = words.into_iter().find_map(|(start, word)| (!word.trim().is_empty()).then_some(offset + start));
        next.unwrap_or(self.content.len())
    }

    fn word_around(&self, offset: usize) -> Range<usize> {
        let mut words = self.content.split_word_bound_indices().map(|(start, word)| start..start + word.len());
        words.find(|word| offset < word.end).unwrap_or(offset..offset)
    }

    fn lines(&self, style: &TextStyle, wrap_width: Option<Pixels>, window: &Window, cx: &App) -> Option<TextLines> {
        let color = if !self.content.is_empty() {
            style.color
        } else if self.has_lines {
            cx.global::<Theme>().text_secondary.into()
        } else {
            style.color.opacity(0.5)
        };
        let text = if self.content.is_empty() { self.placeholder.clone() } else { self.shown_text() };
        let rem_size = window.rem_size();
        let font_size = style.font_size.to_pixels(rem_size);
        let look = TextLook {
            font: style.font(),
            font_size,
            line_height: style.line_height_in_pixels(rem_size),
            wrap_width: wrap_width.filter(|_| self.has_lines).map(|width| width - CURSOR_WIDTH),
            starts_right: style.direction.is_rtl(),
        };
        let runs = self.text_runs(text.len(), look.font.clone(), color);
        TextLines::new(text, look, &runs, window)
            .inspect_err(|error| log::warn!("couldn't lay out the text: {error:#}"))
            .ok()
    }

    fn text_runs(&self, len: usize, font: Font, color: Hsla) -> Vec<TextRun> {
        let run = TextRun { len, font, color, background_color: None, underline: None, strikethrough: None };
        let Some(marked_range) = self.marked_range.as_ref().map(|range| self.range_to_shown(range)) else {
            return vec![run];
        };
        [
            TextRun { len: marked_range.start, ..run.clone() },
            TextRun {
                len: marked_range.end - marked_range.start,
                underline: Some(UnderlineStyle { color: Some(color), thickness: px(1.0), wavy: false }),
                ..run.clone()
            },
            TextRun { len: len - marked_range.end, ..run },
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect()
    }
}

fn bind_keys(cx: &mut App) {
    if cx.has_global::<KeysBound>() {
        return;
    }
    cx.set_global(KeysBound);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some(CONTEXT)),
        KeyBinding::new("delete", Delete, Some(CONTEXT)),
        KeyBinding::new("left", Left, Some(CONTEXT)),
        KeyBinding::new("right", Right, Some(CONTEXT)),
        KeyBinding::new("shift-left", SelectLeft, Some(CONTEXT)),
        KeyBinding::new("shift-right", SelectRight, Some(CONTEXT)),
        KeyBinding::new("ctrl-a", SelectAll, Some(CONTEXT)),
        KeyBinding::new("cmd-a", SelectAll, Some(CONTEXT)),
        KeyBinding::new("ctrl-v", Paste, Some(CONTEXT)),
        KeyBinding::new("cmd-v", Paste, Some(CONTEXT)),
        KeyBinding::new("ctrl-c", Copy, Some(CONTEXT)),
        KeyBinding::new("cmd-c", Copy, Some(CONTEXT)),
        KeyBinding::new("ctrl-x", Cut, Some(CONTEXT)),
        KeyBinding::new("cmd-x", Cut, Some(CONTEXT)),
        KeyBinding::new("home", Home, Some(CONTEXT)),
        KeyBinding::new("end", End, Some(CONTEXT)),
        KeyBinding::new("escape", CloseMenu, Some(CONTEXT)),
        KeyBinding::new("enter", NewLine, Some(LINES_KEYS)),
        KeyBinding::new("shift-enter", NewLine, Some(LINES_KEYS)),
        KeyBinding::new("up", Up, Some(LINES_KEYS)),
        KeyBinding::new("down", Down, Some(LINES_KEYS)),
        KeyBinding::new("shift-up", SelectUp, Some(LINES_KEYS)),
        KeyBinding::new("shift-down", SelectDown, Some(LINES_KEYS)),
        KeyBinding::new("shift-home", SelectHome, Some(LINES_KEYS)),
        KeyBinding::new("shift-end", SelectEnd, Some(LINES_KEYS)),
        KeyBinding::new("ctrl-home", Top, Some(LINES_KEYS)),
        KeyBinding::new("ctrl-end", Bottom, Some(LINES_KEYS)),
        KeyBinding::new("ctrl-shift-home", SelectTop, Some(LINES_KEYS)),
        KeyBinding::new("ctrl-shift-end", SelectBottom, Some(LINES_KEYS)),
        KeyBinding::new("ctrl-left", WordLeft, Some(LINES_KEYS)),
        KeyBinding::new("ctrl-right", WordRight, Some(LINES_KEYS)),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, Some(LINES_KEYS)),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, Some(LINES_KEYS)),
        KeyBinding::new("ctrl-backspace", BackspaceWord, Some(LINES_KEYS)),
        KeyBinding::new("ctrl-delete", DeleteWord, Some(LINES_KEYS)),
    ]);
    if SYSTEM.has_command_key {
        cx.bind_keys([
            KeyBinding::new("cmd-left", Home, Some(CONTEXT)),
            KeyBinding::new("cmd-right", End, Some(CONTEXT)),
            KeyBinding::new("cmd-shift-left", SelectHome, Some(LINES_KEYS)),
            KeyBinding::new("cmd-shift-right", SelectEnd, Some(LINES_KEYS)),
            KeyBinding::new("cmd-up", Top, Some(LINES_KEYS)),
            KeyBinding::new("cmd-down", Bottom, Some(LINES_KEYS)),
            KeyBinding::new("cmd-shift-up", SelectTop, Some(LINES_KEYS)),
            KeyBinding::new("cmd-shift-down", SelectBottom, Some(LINES_KEYS)),
            KeyBinding::new("alt-left", WordLeft, Some(LINES_KEYS)),
            KeyBinding::new("alt-right", WordRight, Some(LINES_KEYS)),
            KeyBinding::new("alt-shift-left", SelectWordLeft, Some(LINES_KEYS)),
            KeyBinding::new("alt-shift-right", SelectWordRight, Some(LINES_KEYS)),
            KeyBinding::new("alt-backspace", BackspaceWord, Some(LINES_KEYS)),
            KeyBinding::new("alt-delete", DeleteWord, Some(LINES_KEYS)),
        ]);
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        let actual = self.range_to_utf16(&range);
        let length = actual.len();
        actual_range.replace(actual);
        if self.is_hidden {
            return Some(DOT.repeat(length));
        }
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected_range), reversed: self.selection_reversed })
    }

    fn set_selected_text_range(&mut self, range_utf16: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn text_input_configuration(&mut self, _: &mut Window, _: &mut Context<Self>) -> TextInputConfiguration {
        self.keyboard.clone()
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.column = None;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
        cx.emit(Edited);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        self.column = None;

        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
        cx.emit(Edited);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.last_layout.as_ref()?;
        if self.content.is_empty() {
            return Some(Bounds::new(bounds.origin, size(px(0.), layout.look().line_height)));
        }
        // An IME can request bounds after changing the text, before the next paint.
        let refreshed_layout;
        let text = self.shown_text();
        let layout = if *layout.text() == text {
            layout
        } else {
            let look = layout.look().clone();
            let runs = self.text_runs(text.len(), look.font.clone(), black());
            refreshed_layout = TextLines::new(text, look, &runs, window).ok()?;
            &refreshed_layout
        };
        let range = self.range_to_shown(&self.range_from_utf16(&range_utf16));
        let (start, end) = (layout.position(range.start), layout.position(range.end));
        let right = if end.y == start.y { end.x } else { layout.width() };
        let corner = point(right, start.y + layout.look().line_height);
        Some(Bounds::from_corners(bounds.origin + start, bounds.origin + corner))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx).into_iter().collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        let last_layout = self.last_layout.as_ref()?;

        if *last_layout.text() != self.shown_text() {
            return None;
        }
        Some(self.offset_to_utf16(self.offset_from_shown(last_layout.index_at(line_point))))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    lines: Option<TextLines>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    bounds: Bounds<Pixels>,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if self.input.read(cx).has_lines {
            let (input, text_style) = (self.input.clone(), window.text_style());
            let layout = window.request_measured_layout(style, move |known, available, window, cx| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                });
                let lines = input.read(cx).lines(&text_style, width, window, cx);
                lines.map_or_else(Default::default, |lines| size(width.unwrap_or(lines.width()), lines.height()))
            });
            return (layout, ());
        }
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let selected_range = input.range_to_shown(&input.selected_range);
        let style = window.text_style();
        let lines = input.lines(&style, Some(bounds.size.width), window, cx);
        let Some(lines) = lines else {
            return PrepaintState { lines: None, cursor: None, selection: Vec::new(), bounds };
        };

        let cursor = lines.position(input.offset_to_shown(input.cursor_offset()));
        let mut left = bounds.left();
        if !input.has_lines {
            let room = (bounds.size.width - CURSOR_WIDTH).max(px(0.0));
            let end = (lines.width() - room).max(px(0.0));
            let scroll = if input.focus_handle.is_focused(window) {
                input.scroll.clamp((cursor.x - room).max(px(0.0)), cursor.x).min(end)
            } else if is_right_to_left(lines.text()) {
                end
            } else {
                px(0.0)
            };
            left -= scroll;
            if window.is_rtl() {
                left += (room - lines.width()).max(px(0.0));
            }
            self.input.update(cx, |input, _| input.scroll = scroll);
        }
        let bounds = Bounds::new(point(left, bounds.top()), bounds.size);
        let (selection, cursor) = if selected_range.is_empty() {
            let cursor = Bounds::new(bounds.origin + cursor, size(CURSOR_WIDTH, lines.look().line_height));
            (Vec::new(), Some(fill(cursor, style.color)))
        } else {
            let color = Hsla::from(cx.global::<Theme>().link).opacity(0.4);
            let area = |area: Bounds<Pixels>| fill(Bounds::new(bounds.origin + area.origin, area.size), color);
            (lines.areas(&selected_range).map(area).collect(), None)
        };
        PrepaintState { lines: Some(lines), cursor, selection, bounds }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let bounds = prepaint.bounds;
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, self.input.clone()), cx);
        for area in prepaint.selection.drain(..) {
            window.paint_quad(area);
        }
        if let Some(lines) = &prepaint.lines {
            lines.paint(bounds.origin, window, cx);
        }

        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }

        self.input.update(cx, |input, _cx| {
            input.last_layout = prepaint.lines.take();
            input.last_bounds = Some(bounds);
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context(if self.has_lines { LINES_CONTEXT } else { CONTEXT })
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .when(self.has_lines, |input| {
                input
                    .on_action(cx.listener(Self::up))
                    .on_action(cx.listener(Self::down))
                    .on_action(cx.listener(Self::select_up))
                    .on_action(cx.listener(Self::select_down))
                    .on_action(cx.listener(Self::select_home))
                    .on_action(cx.listener(Self::select_end))
                    .on_action(cx.listener(Self::top))
                    .on_action(cx.listener(Self::bottom))
                    .on_action(cx.listener(Self::select_top))
                    .on_action(cx.listener(Self::select_bottom))
                    .on_action(cx.listener(Self::word_left))
                    .on_action(cx.listener(Self::word_right))
                    .on_action(cx.listener(Self::select_word_left))
                    .on_action(cx.listener(Self::select_word_right))
                    .on_action(cx.listener(Self::backspace_word))
                    .on_action(cx.listener(Self::delete_word))
                    .on_action(cx.listener(Self::new_line))
            })
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::close_menu))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::open_menu))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .map(|input| {
                if self.has_lines { input.w_full() } else { input.size_full().flex().items_center().overflow_hidden() }
            })
            .child(TextElement { input: cx.entity() })
            .children(self.menu.as_ref().map(|menu| self.render_menu(menu, cx)))
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn is_typing(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains(CONTEXT))
}
