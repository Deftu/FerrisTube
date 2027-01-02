use std::rc::Rc;

use ferristube_backend::{KnownSuggestions, Suggestion, TYPING_PAUSE, unless_offline};
use ferristube_innertube::page_link;
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    Context, Direction, FontWeight, Pixels, Role, ScrollHandle, SharedString, Task, Transformation, div,
    is_right_to_left, percentage, px,
};
use log::Level;

use super::SearchPage;
use crate::field::focus;
use crate::letters::{Grows, are_large};
use crate::press::Touchable;
use crate::tools::hides;
use crate::top_bar::icon_button;

// All guessed.
const ROW: f32 = 48.0;
const ICON: f32 = 22.0;
const BEFORE_TEXT: f32 = 28.0;
const BUTTON: f32 = 44.0;

// What the field offers while someone types.
#[derive(Default)]
pub struct Suggestions {
    list: Rc<[Suggestion]>,
    known: KnownSuggestions,
    scroll: ScrollHandle,
    request: Option<Task<()>>,
}

impl SearchPage {
    pub(super) fn suggest(&mut self, cx: &mut Context<Self>) {
        let query = SharedString::from(self.text(cx).trim().to_owned());
        self.suggestions.request = None;
        cx.notify();
        if page_link(&query).is_some() {
            self.suggestions.list = Rc::default();
            return;
        }
        if query.is_empty() {
            return self.offer(&query, &[], cx);
        }
        if let Some(known) = self.suggestions.known.get(&query) {
            return self.offer(&query, &known, cx);
        }
        if hides(Part::SearchSuggestions, cx) {
            return self.offer(&query, &[], cx);
        }
        // An older answer stays while someone goes on typing, but not longer.
        let older = self.suggestions.list.iter().filter(|suggestion| !suggestion.is_past);
        let older: Vec<_> = older.map(|suggestion| suggestion.text.clone()).collect();
        self.offer(&query, &older, cx);
        let backend = self.backend.clone();
        self.suggestions.request = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING_PAUSE).await;
            let (youtube, asked) = (backend.youtube.clone(), query.clone());
            let answer = match backend.run(async move { youtube.suggestions(&asked).await }).await {
                Ok(answer) => answer,
                Err(error) => return log::log!(unless_offline(&error, Level::Warn), "no suggestions: {error:#}"),
            };
            let _ = this.update(cx, |this, cx| {
                let answer: Rc<[SharedString]> = answer.into_iter().map(Into::into).collect();
                this.offer(&query, &answer, cx);
                this.suggestions.known.keep(query, answer);
                cx.notify();
            });
        }));
    }

    fn offer(&mut self, query: &str, others: &[SharedString], cx: &mut Context<Self>) {
        let past = self.past(cx).like(query);
        self.suggestions.list = Suggestion::list(query, &past, others);
    }

    fn remove(&mut self, text: &str, cx: &mut Context<Self>) {
        self.past(cx).remove(text, &self.backend);
        self.suggest(cx);
    }

    fn clear_past(&mut self, cx: &mut Context<Self>) {
        self.past(cx).clear_own(&self.backend);
        self.suggest(cx);
    }

    pub(super) fn render_suggestions(
        &self,
        below: Pixels,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let list = self.suggestions.list.iter().enumerate();
        let rows = list.map(|(index, suggestion)| self.render_suggestion(index, suggestion, theme, cx));
        let has_clear = self.length == 0 && self.suggestions.list.iter().any(|suggestion| suggestion.is_past);
        let clear = has_clear.then(|| {
            div()
                .id("clear-past-searches")
                .role(Role::Button)
                .aria_label(text::search::CLEAR_ALL_LABEL.get())
                .flex_none()
                .tall(ROW)
                .px_4()
                .flex()
                .items_center()
                .ripples(theme)
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.link)
                .on_click(cx.listener(|this, _, _, cx| this.clear_past(cx)))
                .child(text::search::CLEAR_ALL.get())
        });
        div()
            .id("suggestions")
            .size_full()
            .pb(below)
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.suggestions.scroll)
            .children(rows)
            .children(clear)
    }

    fn render_suggestion(
        &self,
        index: usize,
        suggestion: &Suggestion,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        // Its two parts are one text.
        let is_rtl = is_right_to_left(&suggestion.text);
        let direction = if is_rtl { Direction::RightToLeft } else { Direction::LeftToRight };
        let starts_across = is_rtl != cx.direction().is_rtl();
        let (chosen, taken, removed) = (suggestion.text.clone(), suggestion.text.clone(), suggestion.text.clone());
        let remove = suggestion.is_past.then(|| {
            icon_button("remove", Icon::Close, text::common::REMOVE.get(), 18.0, theme).size(px(BUTTON)).on_click(
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.remove(&removed, cx);
                }),
            )
        });
        // The arrow down, turned to point at the field.
        let turn = if cx.direction().is_rtl() { -0.375 } else { 0.375 };
        let arrow = Icon::Down.view(ICON, theme.text_secondary);
        let arrow = arrow.with_transformation(Transformation::rotate(percentage(turn)));
        let take = div()
            .id("take")
            .role(Role::Button)
            .aria_label(text::search::TAKE_OVER.get())
            .flex_none()
            .size(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .lights_up(theme)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.set_text(taken.clone(), cx);
                focus(&this.input, window, cx);
                this.suggest(cx);
            }))
            .child(arrow);
        let weight = if suggestion.typed.is_empty() { FontWeight::NORMAL } else { FontWeight::BOLD };
        div()
            .id(("suggestion", index))
            .role(Role::Button)
            .aria_label(suggestion.text.clone())
            .flex_none()
            .tall(ROW)
            .pl_4()
            .pr_1()
            .flex()
            .items_center()
            .gap(px(BEFORE_TEXT))
            .text_size(px(16.0))
            .ripples(theme)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_text(chosen.clone(), cx);
                this.submit(window, cx);
            }))
            .child(if suggestion.is_past { Icon::History } else { Icon::Search }.view(ICON, theme.text))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .direction(direction)
                    .when(starts_across, Styled::justify_end)
                    .when(are_large(), Styled::flex_wrap)
                    .child(div().flex_none().child(suggestion.typed.clone()))
                    .child(div().min_w_0().truncate().font_weight(weight).child(suggestion.added.clone())),
            )
            .child(div().flex_none().flex().children(remove).child(take))
    }
}
