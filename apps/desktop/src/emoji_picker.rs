use std::ops::Range;
use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::{EmojiGroupKind, EmojiSet};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Global,
    KeyBinding, MouseButton, ObjectFit, ScrollStrategy, SharedString, Stateful, Subscription, UniformListScrollHandle,
    Window, actions, div, img, px, transparent_black, uniform_list,
};

use crate::icons::Icon;
use crate::settings::Settings;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const CONTEXT: &str = "EmojiPicker";
// The arrows would move through the words of the search instead.
const KEYS: &str = "EmojiPicker > TextInput";
const CELL: f32 = 36.0;
const PICTURE: f32 = 24.0;
const HEIGHT: f32 = 252.0;
const MAX_WIDTH: f32 = 440.0;
const PADDING: f32 = 8.0;
const LOCKED: f32 = 0.35;
const MAX_RECENT: usize = 24;

actions!(emoji_picker, [Up, Down, Left, Right, NextGroup, PreviousGroup, Pick, Close]);

// Everything that can be picked in one place. Made once, however many pickers show it.
pub struct EmojiChoices {
    groups: Vec<Group>,
    all: Vec<Choice>,
}

struct Group {
    name: SharedString,
    sign: Sign,
    choices: Range<usize>,
}

#[derive(Clone)]
enum Sign {
    Icon(Icon),
    Emoji(SharedString),
    Picture(SharedString),
}

struct Choice {
    // What goes into the text.
    text: SharedString,
    picture: Option<SharedString>,
    name: SharedString,
    // What the search looks through, in lower case.
    words: String,
    is_locked: bool,
}

pub enum EmojiEvent {
    Pick(SharedString),
    Close,
}

// The person's choice goes to whoever opened it, which keeps the text and its own focus.
pub struct EmojiPicker {
    choices: Rc<EmojiChoices>,
    search: Entity<TextInput>,
    recent: Vec<usize>,
    // Places in `choices`, only while there are words to look for.
    found: Option<Vec<usize>>,
    columns: usize,
    rows: Rc<[Row]>,
    // A row, and a place in it.
    cursor: Option<(usize, usize)>,
    scroll: UniformListScrollHandle,
    _edits: Subscription,
}

#[derive(Clone)]
enum Row {
    Title(SharedString, usize),
    Cells(Rc<[usize]>),
}

impl EventEmitter<EmojiEvent> for EmojiPicker {}

impl EmojiChoices {
    // Without groups of YouTube's, it has the standard ones.
    pub fn new(set: &EmojiSet) -> Self {
        let mut this = Self { groups: Vec::new(), all: Vec::new() };
        for group in &set.groups {
            let start = this.all.len();
            this.all.extend(group.emojis.iter().map(|emoji| {
                let picture = emoji.picture.clone().map(SharedString::from);
                Choice::new(emoji.text.clone().into(), picture, emoji.is_locked)
            }));
            let first = this.all.get(start).and_then(|choice| choice.picture.clone());
            let sign = match group.kind {
                EmojiGroupKind::YouTube => Sign::Icon(Icon::PlayCircle),
                EmojiGroupKind::Channel | EmojiGroupKind::Other => {
                    first.map_or(Sign::Icon(Icon::Memberships), Sign::Picture)
                }
                EmojiGroupKind::People => Sign::Emoji("😀".into()),
                EmojiGroupKind::Nature => Sign::Emoji("🐻".into()),
                EmojiGroupKind::Food => Sign::Emoji("🍔".into()),
                EmojiGroupKind::Travel => Sign::Emoji("🚗".into()),
                EmojiGroupKind::Activities => Sign::Emoji("⚽".into()),
                EmojiGroupKind::Objects => Sign::Emoji("💡".into()),
                EmojiGroupKind::Symbols => Sign::Emoji("💜".into()),
            };
            let choices = start..this.all.len();
            this.groups.push(Group { name: group.name.clone().into(), sign, choices });
        }
        if !set.groups.iter().any(|group| group.kind == EmojiGroupKind::People) {
            this.add_standard();
        }
        this
    }

    fn add_standard(&mut self) {
        for group in emojis::Group::iter() {
            let start = self.all.len();
            self.all.extend(group.emojis().map(|emoji| Choice::new(emoji.as_str().into(), None, false)));
            let name = match group {
                emojis::Group::SmileysAndEmotion => "Smileys",
                emojis::Group::PeopleAndBody => "People",
                emojis::Group::AnimalsAndNature => "Nature",
                emojis::Group::FoodAndDrink => "Food",
                emojis::Group::TravelAndPlaces => "Travel",
                emojis::Group::Activities => "Activities",
                emojis::Group::Objects => "Objects",
                emojis::Group::Symbols => "Symbols",
                emojis::Group::Flags => "Flags",
            };
            let sign = Sign::Emoji(self.all.get(start).map(|choice| choice.text.clone()).unwrap_or_default());
            self.groups.push(Group { name: name.into(), sign, choices: start..self.all.len() });
        }
    }
}

impl Choice {
    fn new(text: SharedString, picture: Option<SharedString>, is_locked: bool) -> Self {
        let known = emojis::get(&text).filter(|_| picture.is_none());
        let name = known.map_or_else(|| text.trim_matches(':').replace('-', " "), |emoji| emoji.name().to_owned());
        let mut words = name.to_lowercase();
        for shortcode in known.into_iter().flat_map(|emoji| emoji.shortcodes()) {
            words.push(' ');
            words.extend(shortcode.chars().map(|letter| if letter == '_' { ' ' } else { letter }));
        }
        let name = if is_locked { format!("{name} (members only)") } else { name };
        Self { text, picture, name: name.into(), words, is_locked }
    }

    fn view(&self) -> AnyElement {
        match &self.picture {
            Some(picture) => img(picture.clone()).size(px(PICTURE)).object_fit(ObjectFit::Contain).into_any_element(),
            None => self.text.clone().into_any_element(),
        }
    }
}

struct KeysBound;

impl Global for KeysBound {}

impl EmojiPicker {
    pub fn new(choices: Rc<EmojiChoices>, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new(word(Word::SearchEmoji, cx), cx));
        // After the ones of the text field, which would win otherwise.
        if !cx.has_global::<KeysBound>() {
            cx.set_global(KeysBound);
            cx.bind_keys([
                KeyBinding::new("up", Up, Some(KEYS)),
                KeyBinding::new("down", Down, Some(KEYS)),
                KeyBinding::new("left", Left, Some(KEYS)),
                KeyBinding::new("right", Right, Some(KEYS)),
                KeyBinding::new("tab", NextGroup, Some(KEYS)),
                KeyBinding::new("shift-tab", PreviousGroup, Some(KEYS)),
                KeyBinding::new("enter", Pick, Some(KEYS)),
                KeyBinding::new("escape", Close, Some(KEYS)),
                KeyBinding::new("escape", Close, Some(CONTEXT)),
            ]);
        }
        let edits = cx.subscribe(&search, |this, _, _: &Edited, cx| this.look(cx));
        let known = &cx.global::<Settings>().recent_emojis;
        let place = |text: &String| choices.all.iter().position(|choice| *choice.text == **text && !choice.is_locked);
        let recent = known.iter().filter_map(place).collect();
        let mut this = Self {
            choices,
            search,
            recent,
            found: None,
            columns: 0,
            rows: Rc::default(),
            cursor: None,
            scroll: UniformListScrollHandle::new(),
            _edits: edits,
        };
        this.lay_out(8);
        this
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let text = self.search.read(cx).text().to_lowercase();
        let words: Vec<_> = text.split_whitespace().map(|word| word.trim_matches(':')).collect();
        self.found = (!words.is_empty()).then(|| {
            let mut found: Vec<_> = (0..self.choices.all.len())
                .filter(|&index| {
                    let choice = &self.choices.all[index];
                    !choice.is_locked && words.iter().all(|word| choice.words.contains(word))
                })
                .collect();
            // The whole name is closest, then a word that starts like this, then one with it in the middle.
            found.sort_by_cached_key(|&index| {
                let choice = &self.choices.all[index];
                match words[0] {
                    word if choice.name.eq_ignore_ascii_case(word) => 0,
                    word if choice.words.starts_with(word) => 1,
                    word if choice.words.split(' ').any(|other| other.starts_with(word)) => 2,
                    _ => 3,
                }
            });
            found
        });
        self.lay_out(self.columns);
        // Enter takes the closest one.
        self.cursor = self.found.as_ref().filter(|found| !found.is_empty()).map(|_| (0, 0));
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn lay_out(&mut self, columns: usize) {
        self.columns = columns;
        let mut rows = Vec::new();
        let mut add = |choices: &[usize]| rows.extend(choices.chunks(columns).map(|cells| Row::Cells(cells.into())));
        if let Some(found) = &self.found {
            add(found);
        } else {
            let mut all = Vec::new();
            if !self.recent.is_empty() {
                all.push(Row::Title("Recent".into(), 0));
                all.extend(self.recent.chunks(columns).map(|cells| Row::Cells(cells.into())));
            }
            for (index, group) in self.choices.groups.iter().enumerate() {
                all.push(Row::Title(group.name.clone(), index + 1));
                let choices: Vec<_> = group.choices.clone().collect();
                all.extend(choices.chunks(columns).map(|cells| Row::Cells(cells.into())));
            }
            rows = all;
        }
        self.rows = rows.into();
        self.cursor = None;
    }

    fn cells(&self, row: usize) -> Option<&Rc<[usize]>> {
        match self.rows.get(row)? {
            Row::Cells(cells) => Some(cells),
            Row::Title(..) => None,
        }
    }

    fn next_cells(&self, from: usize, is_down: bool) -> Option<usize> {
        let mut rows: Box<dyn Iterator<Item = usize>> =
            if is_down { Box::new(from..self.rows.len()) } else { Box::new((0..=from).rev()) };
        rows.find(|row| self.cells(*row).is_some())
    }

    fn set_cursor(&mut self, row: usize, column: usize, cx: &mut Context<Self>) {
        let Some(count) = self.cells(row).map(|cells| cells.len()) else { return };
        self.cursor = Some((row, column.min(count - 1)));
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn step_row(&mut self, is_down: bool, cx: &mut Context<Self>) {
        let (from, column) = match self.cursor {
            Some((row, column)) if is_down => (row + 1, column),
            Some((0, _)) => return,
            Some((row, column)) => (row - 1, column),
            None => (0, 0),
        };
        if let Some(row) = self.next_cells(from, is_down || self.cursor.is_none()) {
            self.set_cursor(row, column, cx);
        }
    }

    fn step_cell(&mut self, is_right: bool, cx: &mut Context<Self>) {
        let Some((row, column)) = self.cursor else { return self.step_row(true, cx) };
        let count = self.cells(row).map_or(0, |cells| cells.len());
        match is_right {
            true if column + 1 < count => self.set_cursor(row, column + 1, cx),
            true => {
                if let Some(next) = self.next_cells(row + 1, true) {
                    self.set_cursor(next, 0, cx);
                }
            }
            false if column > 0 => self.set_cursor(row, column - 1, cx),
            false => {
                if let Some(before) = row.checked_sub(1).and_then(|row| self.next_cells(row, false)) {
                    self.set_cursor(before, usize::MAX, cx);
                }
            }
        }
    }

    fn step_group(&mut self, is_down: bool, cx: &mut Context<Self>) {
        let now = self.cursor.map_or(0, |(row, _)| row);
        let is_title = |row: &usize| matches!(self.rows.get(*row), Some(Row::Title(..)));
        // The title right above the cursor is its own.
        let own = (0..=now).rev().find(is_title).unwrap_or(0);
        let title = match (is_down, self.cursor) {
            (true, None) => Some(own),
            (true, Some(_)) => (now + 1..self.rows.len()).find(is_title),
            (false, _) => (0..own).rev().find(is_title),
        };
        if let Some(title) = title {
            self.go_to_title(title, cx);
        }
    }

    fn go_to_title(&mut self, title: usize, cx: &mut Context<Self>) {
        self.cursor = Some((title + 1, 0));
        self.scroll.scroll_to_item_strict(title, ScrollStrategy::Top);
        cx.notify();
    }

    fn pick_at_cursor(&mut self, cx: &mut Context<Self>) {
        let index = self.cursor.and_then(|(row, column)| self.cells(row)?.get(column).copied());
        if let Some(index) = index {
            self.pick(index, cx);
        }
    }

    // What was picked now is only among the recent ones next time, so nothing moves under the mouse.
    fn pick(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(choice) = self.choices.all.get(index).filter(|choice| !choice.is_locked) else { return };
        let text = choice.text.clone();
        let recent = &mut cx.global_mut::<Settings>().recent_emojis;
        if recent.first().is_none_or(|last| *last != *text) {
            recent.retain(|other| *other != *text);
            recent.insert(0, text.to_string());
            recent.truncate(MAX_RECENT);
            cx.global::<Settings>().save(cx);
        }
        cx.emit(EmojiEvent::Pick(text));
    }

    fn open_group(&mut self, group: usize, cx: &mut Context<Self>) {
        if self.found.is_some() {
            self.search.update(cx, |search, cx| search.set_text("", cx));
            self.found = None;
            self.lay_out(self.columns);
        }
        let title = self.rows.iter().position(|row| matches!(row, Row::Title(_, index) if *index == group));
        if let Some(title) = title {
            self.go_to_title(title, cx);
        }
    }

    fn render_groups(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let recent = (!self.recent.is_empty()).then(|| (0, "Recent".into(), Sign::Icon(Icon::History)));
        let groups = self.choices.groups.iter().enumerate();
        let groups = groups.map(|(index, group)| (index + 1, group.name.clone(), group.sign.clone()));
        let hover = theme.chip;
        let buttons = recent.into_iter().chain(groups).map(|(index, name, sign): (usize, SharedString, Sign)| {
            let sign = match sign {
                Sign::Icon(icon) => icon.view(20.0, theme.text_secondary).into_any_element(),
                Sign::Emoji(emoji) => emoji.into_any_element(),
                Sign::Picture(picture) => img(picture).size(px(20.0)).object_fit(ObjectFit::Contain).into_any_element(),
            };
            div()
                .id(("group", index))
                .flex_1()
                .h(px(CELL))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .tooltip(tooltip(name))
                .child(sign)
                .on_click(cx.listener(move |this, _, _, cx| this.open_group(index, cx)))
        });
        div().flex().text_size(px(18.0)).children(buttons)
    }

    fn render_rows(&self, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (rows, choices, cursor) = (self.rows.clone(), self.choices.clone(), self.cursor);
        let (hover, ring, quiet) = (theme.chip_hover, theme.text, theme.text_secondary);
        let this = cx.weak_entity();
        uniform_list("emojis", rows.len(), move |range, _, _| {
            let cell = |row: usize, column: usize, index: usize| -> Stateful<Div> {
                let choice = &choices.all[index];
                let cell = div()
                    .id(ElementId::from(column))
                    .size(px(CELL))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.0))
                    .border_2()
                    .border_color(transparent_black())
                    .child(choice.view());
                if choice.is_locked {
                    return cell.opacity(LOCKED).tooltip(tooltip(choice.name.clone()));
                }
                let this = this.clone();
                cell.cursor_pointer()
                    .when(cursor == Some((row, column)), |cell| cell.border_color(ring))
                    .hover(move |style| style.bg(hover))
                    .tooltip(tooltip(choice.name.clone()))
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.pick(index, cx));
                    })
            };
            let row = |row: usize| match &rows[row] {
                Row::Title(name, _) => div()
                    .id(("title", row))
                    .h(px(CELL))
                    .px_1()
                    .pt_2()
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(quiet)
                    .child(name.clone()),
                Row::Cells(cells) => {
                    let cells = cells.iter().enumerate().map(|(column, index)| cell(row, column, *index));
                    div().id(("cells", row)).h(px(CELL)).flex().children(cells)
                }
            };
            range.map(row).collect()
        })
        .track_scroll(&self.scroll)
        .size_full()
    }
}

impl Focusable for EmojiPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl Render for EmojiPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let is_empty = self.rows.is_empty();
        let this = cx.weak_entity();
        let search = div()
            .h(px(36.0))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .border_1()
            .border_color(theme.outline)
            .cursor_text()
            .child(Icon::Search.view(20.0, theme.text_secondary))
            .child(div().flex_1().min_w_0().h_full().child(self.search.clone()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.search.focus_handle(cx), cx)),
            );
        let rows = div()
            .h(px(HEIGHT))
            .text_size(px(PICTURE - 2.0))
            .line_height(px(CELL - 4.0))
            // Only the frame before says how wide it is.
            .on_children_prepainted(move |bounds, window, cx| {
                let Some(width) = bounds.first().map(|bounds| f32::from(bounds.size.width)) else { return };
                let columns = ((width / CELL) as usize).max(1);
                let this = this.clone();
                window.defer(cx, move |_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.columns != columns {
                            this.lay_out(columns);
                            cx.notify();
                        }
                    });
                });
            })
            .child(if is_empty {
                let text = div().size_full().flex().items_center().justify_center().text_size(px(14.0));
                text.text_color(theme.text_secondary).child(word(Word::NoEmoji, cx)).into_any_element()
            } else {
                self.render_rows(theme, cx).into_any_element()
            });
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Up, _, cx| this.step_row(false, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.step_row(true, cx)))
            .on_action(cx.listener(|this, _: &Left, _, cx| this.step_cell(cx.direction().is_rtl(), cx)))
            .on_action(cx.listener(|this, _: &Right, _, cx| this.step_cell(!cx.direction().is_rtl(), cx)))
            .on_action(cx.listener(|this, _: &NextGroup, _, cx| this.step_group(true, cx)))
            .on_action(cx.listener(|this, _: &PreviousGroup, _, cx| this.step_group(false, cx)))
            .on_action(cx.listener(|this, _: &Pick, _, cx| this.pick_at_cursor(cx)))
            .on_action(cx.listener(|_, _: &Close, _, cx| cx.emit(EmojiEvent::Close)))
            // Whatever has the focus keeps it.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .w_full()
            .max_w(px(MAX_WIDTH))
            .p(px(PADDING))
            .flex()
            .flex_col()
            .gap_1()
            .rounded(px(12.0))
            .border_1()
            .border_color(theme.outline)
            .text_size(px(14.0))
            .text_color(theme.text)
            .child(search)
            .child(self.render_groups(theme, cx))
            .child(rows)
    }
}
