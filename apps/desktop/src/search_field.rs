use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use ferristube_innertube::page_link;
use ferristube_streamer::Cover;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    App, Context, Direction, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyBinding, MouseButton,
    Pixels, ScrollHandle, SharedString, Stateful, Subscription, Task, Window, actions, deferred, div, is_right_to_left,
    px,
};

use crate::backend::Backend;
use crate::extensions::hides;
use crate::form::reachable;
use crate::icons::Icon;
use crate::motion::{Look, Presence};
use crate::past_searches::PastSearches;
use crate::popover::{Origin, card, popover};
use crate::streamer::{Streamer, covers};
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const CONTEXT: &str = "SearchField";
// The margins of the top bar, and a little more.
const BELOW_LIST: f32 = 20.0;
const HEIGHT: f32 = 40.0;
const BUTTON_WIDTH: f32 = 64.0;
// Room for the icon that is there while someone types.
const ICON_WIDTH: f32 = 32.0;
// In a narrower window the text needs that room.
const ICON_FROM: f32 = 1240.0;
const MIN_LIST_WIDTH: f32 = 320.0;
const TYPING_PAUSE: Duration = Duration::from_millis(120);
const MAX_KNOWN: usize = 32;

actions!(search_field, [Submit, Next, Previous, Dismiss, Forget]);

pub struct SearchField {
    backend: Backend,
    input: Entity<TextInput>,
    // What was typed, while the field shows a suggestion instead.
    typed: SharedString,
    suggestions: Rc<[Suggestion]>,
    chosen: Option<usize>,
    scroll: ScrollHandle,
    is_open: bool,
    list: Presence,
    // Answers for earlier texts, oldest first.
    known: VecDeque<(SharedString, Rc<[SharedString]>)>,
    request: Option<Task<()>>,
    // These need the window, which there is only while drawing.
    focus_changes: Option<[Subscription; 2]>,
    _edits: Subscription,
}

struct Suggestion {
    text: SharedString,
    // Both parts of `text`: what was already typed, and the rest.
    typed: SharedString,
    added: SharedString,
    // Someone searched for it here before.
    is_past: bool,
}

pub struct Submitted(pub String);

impl EventEmitter<Submitted> for SearchField {}

impl SearchField {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        cx.bind_keys([
            KeyBinding::new("enter", Submit, Some(CONTEXT)),
            KeyBinding::new("down", Next, Some(CONTEXT)),
            KeyBinding::new("up", Previous, Some(CONTEXT)),
            KeyBinding::new("escape", Dismiss, Some(CONTEXT)),
            KeyBinding::new("shift-delete", Forget, Some(CONTEXT)),
        ]);
        let placeholder = placeholder.into();
        let input = cx.new(|cx| TextInput::new(placeholder, cx));
        Self {
            backend: cx.global::<Backend>().clone(),
            typed: SharedString::default(),
            suggestions: Rc::default(),
            chosen: None,
            scroll: ScrollHandle::new(),
            is_open: false,
            list: Presence::hidden(),
            known: VecDeque::new(),
            request: None,
            focus_changes: None,
            _edits: cx.subscribe(&input, |this, input, _: &Edited, cx| {
                this.typed = input.read(cx).text().clone();
                this.suggest(cx);
            }),
            input,
        }
    }

    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.typed = text.into();
        self.input.update(cx, |input, cx| input.set_text(self.typed.clone(), cx));
        self.close(cx);
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle(cx), cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.is_open = false;
        self.chosen = None;
        self.request = None;
        cx.notify();
    }

    fn suggest(&mut self, cx: &mut Context<Self>) {
        let query = SharedString::from(self.typed.trim().to_owned());
        self.chosen = None;
        self.request = None;
        cx.notify();
        let has_none = hides(Part::SearchSuggestions, cx) || covers(Cover::Typing, cx);
        if page_link(&query).is_some() || has_none {
            self.is_open = false;
            return;
        }
        if query.is_empty() {
            self.offer(&query, &[], cx);
            self.is_open = !self.suggestions.is_empty();
            return;
        }
        if let Some(known) = self.known.iter().find(|(text, _)| *text == query).map(|(_, known)| known.clone()) {
            self.offer(&query, &known, cx);
            self.is_open = true;
            return;
        }
        // An older answer stays while someone goes on typing, but not longer.
        let older = self.suggestions.iter().filter(|suggestion| self.is_open && !suggestion.is_past);
        let older: Vec<_> = older.map(|suggestion| suggestion.text.clone()).collect();
        self.offer(&query, &older, cx);
        self.is_open = true;
        let backend = self.backend.clone();
        self.request = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING_PAUSE).await;
            let answer = backend.run({
                let (youtube, query) = (backend.youtube.clone(), query.clone());
                async move { youtube.suggestions(&query).await }
            });
            let answer = match answer.await {
                Ok(answer) => answer,
                Err(error) => {
                    log::warn!("{error:#}");
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| {
                let answer: Rc<[SharedString]> = answer.into_iter().map(Into::into).collect();
                // Someone may be going through the list with the arrows.
                if this.chosen.is_none() {
                    this.offer(&query, &answer, cx);
                }
                if this.known.len() == MAX_KNOWN {
                    this.known.pop_front();
                }
                this.known.push_back((query, answer));
                cx.notify();
            });
        }));
    }

    // Shows what was searched for before, and then what others search for.
    fn offer(&mut self, query: &str, others: &[SharedString], cx: &mut App) {
        let is_private = cx.global::<Streamer>().is_on();
        let past = if is_private { Vec::new() } else { PastSearches::of(cx).like(query) };
        let is_new = |text: &&SharedString| !past.contains(text);
        let others = others.iter().filter(is_new).map(|text| Suggestion::new(text.clone(), query, false));
        self.suggestions = past.iter().map(|text| Suggestion::new(text.clone(), query, true)).chain(others).collect();
    }

    // Only while the list has nothing else.
    fn has_clear(&self) -> bool {
        self.typed.trim().is_empty() && self.suggestions.iter().any(|suggestion| suggestion.is_past)
    }

    fn remove(&mut self, text: &str, cx: &mut Context<Self>) {
        PastSearches::of(cx).remove(text, &self.backend);
        self.input.update(cx, |input, cx| input.set_text(self.typed.clone(), cx));
        self.suggest(cx);
    }

    fn clear_past(&mut self, cx: &mut Context<Self>) {
        PastSearches::of(cx).clear_own(&self.backend);
        self.close(cx);
    }

    fn forget(&mut self, _: &Forget, _: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.chosen.filter(|_| self.is_open).and_then(|chosen| self.suggestions.get(chosen));
        match chosen.filter(|chosen| chosen.is_past).map(|chosen| chosen.text.clone()) {
            Some(text) => self.remove(&text, cx),
            None => cx.propagate(),
        }
    }

    // Goes through the suggestions and the typed text, round and round.
    fn choose(&mut self, step: isize, cx: &mut Context<Self>) {
        if !self.is_open || self.suggestions.is_empty() {
            self.suggest(cx);
            return;
        }
        self.request = None;
        let count = self.suggestions.len() as isize + 1 + isize::from(self.has_clear());
        let place = self.chosen.map_or(0, |chosen| chosen as isize + 1);
        let next = (place + step).rem_euclid(count) as usize;
        self.chosen = next.checked_sub(1);
        if let Some(chosen) = self.chosen {
            self.scroll.scroll_to_item(chosen);
        }
        let chosen = self.chosen.and_then(|chosen| self.suggestions.get(chosen));
        let text = chosen.map_or(&self.typed, |chosen| &chosen.text).clone();
        self.input.update(cx, |input, cx| input.set_text(text, cx));
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.is_open && self.chosen == Some(self.suggestions.len()) {
            return self.clear_past(cx);
        }
        self.typed = self.input.read(cx).text().clone();
        self.close(cx);
        cx.emit(Submitted(self.typed.to_string()));
    }

    fn dismiss(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open {
            cx.propagate();
            return;
        }
        self.input.update(cx, |input, cx| input.set_text(self.typed.clone(), cx));
        self.close(cx);
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_text("", cx);
        self.focus(window, cx);
        self.suggest(cx);
    }

    fn follow_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_changes.is_some() {
            return;
        }
        let focus = self.focus_handle(cx);
        self.focus_changes = Some([
            cx.on_focus(&focus, window, |this, _, cx| this.suggest(cx)),
            cx.on_blur(&focus, window, |this, _, cx| {
                this.typed = this.input.read(cx).text().clone();
                this.close(cx);
            }),
        ]);
    }

    fn render_input(&self, has_icon: bool, is_focused: bool, theme: &Theme, cx: &Context<Self>) -> Div {
        let hover = theme.chip;
        let has_text = !self.input.read(cx).text().is_empty();
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .pl_4()
            .pr_1()
            .rounded_l_full()
            .border_1()
            .border_color(if is_focused { theme.link } else { theme.outline })
            .when(is_focused && has_icon, |field| {
                field.child(div().flex_none().w(px(ICON_WIDTH)).child(Icon::Search.view(20.0, theme.text)))
            })
            .child(div().flex_1().min_w_0().h_full().child(self.input.clone()))
            .when(has_text, |field| {
                field.child(
                    reachable(div().id("clear-search"), theme.text)
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(32.0))
                        .rounded_full()
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .tooltip(tooltip("Clear search query"))
                        .child(Icon::Close.view(24.0, theme.text))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(cx.listener(|this, _, window, cx| this.clear(window, cx))),
                )
            })
    }

    fn render_suggestions(
        &self,
        look: Look,
        left: f32,
        room: Pixels,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let rows = self
            .suggestions
            .iter()
            .enumerate()
            .map(|(index, suggestion)| self.render_suggestion(index, suggestion, theme, cx));
        let hover = theme.chip;
        let clear = self.has_clear().then(|| {
            div()
                .id("clear-past-searches")
                .flex_none()
                .h(px(32.0))
                .px_4()
                .flex()
                .items_center()
                .justify_end()
                .cursor_pointer()
                .text_size(px(14.0))
                .text_color(theme.link)
                .aria_label("Clear all past searches")
                .hover(move |style| style.bg(hover))
                .when(self.chosen == Some(self.suggestions.len()), |row| row.bg(hover))
                .child("Clear all")
                .on_click(cx.listener(|this, _, _, cx| this.clear_past(cx)))
        });
        let list = div()
            .id("suggestions")
            .occlude()
            .max_h(room)
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .py_3()
            .border_1()
            .cursor_default()
            // The field would lose the focus, and the list would be gone before the click is over.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .children(rows)
            .children(clear);
        let card = card(theme).border_1().border_color(theme.outline);
        deferred(
            div()
                .absolute()
                .top(px(HEIGHT + 4.0))
                .left(px(left))
                .right(px(BUTTON_WIDTH))
                .min_w(px(MIN_LIST_WIDTH))
                .child(popover(look, Origin::TOP, card, list)),
        )
    }

    fn render_suggestion(
        &self,
        index: usize,
        suggestion: &Suggestion,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        let text = suggestion.text.clone();
        // Its two parts are one text.
        let is_rtl = is_right_to_left(&text);
        let direction = if is_rtl { Direction::RightToLeft } else { Direction::LeftToRight };
        let starts_across = is_rtl != cx.direction().is_rtl();
        let remove = suggestion.is_past.then(|| {
            let text = text.clone();
            div()
                .id("remove-search")
                .flex_none()
                .text_size(px(14.0))
                .text_color(theme.link)
                .aria_label(format!("Remove {text} from your past searches"))
                .hover(|style| style.underline())
                .child("Remove")
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.remove(&text, cx);
                }))
        });
        let weight = if suggestion.typed.is_empty() { FontWeight::NORMAL } else { FontWeight::BOLD };
        div()
            .id(("suggestion", index))
            .flex_none()
            .h(px(32.0))
            .px_4()
            .flex()
            .items_center()
            .gap_4()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(pressed))
            .when(self.chosen == Some(index), |row| row.bg(hover))
            .child(if suggestion.is_past { Icon::History } else { Icon::Search }.view(20.0, theme.text))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .direction(direction)
                    .when(starts_across, |text| text.justify_end())
                    .child(div().flex_none().child(suggestion.typed.clone()))
                    .child(div().min_w_0().truncate().font_weight(weight).child(suggestion.added.clone())),
            )
            .children(remove)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.input.update(cx, |input, cx| input.set_text(text.clone(), cx));
                this.submit(cx);
            }))
    }
}

impl Suggestion {
    fn new(text: SharedString, query: &str, is_past: bool) -> Self {
        let mut query = query.chars().flat_map(char::to_lowercase);
        let same =
            text.chars().take_while(|letter| query.next().is_some_and(|typed| letter.to_lowercase().eq([typed])));
        let (typed, added) = text.split_at(same.map(char::len_utf8).sum());
        let (typed, added) = (typed.to_owned().into(), added.to_owned().into());
        Self { typed, added, text, is_past }
    }
}

impl Focusable for SearchField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for SearchField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_focus(window, cx);
        let is_focused = self.focus_handle(cx).is_focused(window);
        let has_icon = f32::from(window.viewport_size().width) >= ICON_FROM;
        let left = if has_icon && !is_focused { ICON_WIDTH } else { 0.0 };
        // It can be turned on while the list is open.
        let has_past = self.suggestions.iter().any(|suggestion| suggestion.is_past);
        let is_covered = covers(Cover::Typing, cx) || (has_past && cx.global::<Streamer>().is_on());
        let has_list = self.is_open && is_focused && !self.input.read(cx).is_menu_open();
        self.list.set(has_list && !self.suggestions.is_empty() && !is_covered);
        // The list fades out, which is too late for one that nobody may see.
        let list = self.list.look(cx).filter(|_| !self.suggestions.is_empty() && !is_covered);
        let theme = cx.global::<Theme>();
        let hover = theme.chip_hover;
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Submit, _, cx| this.submit(cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.choose(1, cx)))
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.choose(-1, cx)))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::forget))
            .relative()
            .flex()
            .w_full()
            .h(px(HEIGHT))
            .pl(px(left))
            .text_size(px(16.0))
            .child(self.render_input(has_icon, is_focused, theme, cx))
            .child(
                reachable(div().id("search-button"), theme.text)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(BUTTON_WIDTH))
                    .rounded_r_full()
                    .border_1()
                    .border_l_0()
                    .border_color(theme.outline)
                    .bg(theme.chip)
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .tooltip(tooltip("Search"))
                    .child(Icon::Search.view(24.0, theme.text))
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            )
            .children(list.map(|look| {
                let room = window.viewport_size().height - px(HEIGHT + 4.0 + BELOW_LIST);
                self.render_suggestions(look, left, room, theme, cx)
            }))
    }
}
