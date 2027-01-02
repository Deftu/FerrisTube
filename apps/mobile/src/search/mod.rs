mod correction;
mod filters;
mod results;
mod suggestions;

use ferristube_backend::{Backend, PastSearches, Word, word_or};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::text_input::{Edited, TextInput};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, SharedString, Subscription, Window, div, px};

use self::results::Results;
use self::suggestions::Suggestions;
use crate::destination::{Destination, PageEvent};
use crate::field::{focus, search_field, search_input};
use crate::settings::Settings;
use crate::tabs::bar_height;
use crate::top_bar::{TOP_BAR, icon_button};
use crate::wide::page_insets;

// A single edit that brings this much is a paste, not a word that the keyboard finished.
const PASTED: usize = 10;

// The field with its suggestions, and what a search found.
pub struct SearchPage {
    backend: Backend,
    input: Entity<TextInput>,
    // What the field had before the last edit.
    length: usize,
    is_typing: bool,
    // Whether the results came from the field, to which the way back leads then.
    has_typed: bool,
    suggestions: Suggestions,
    // Stays while the person types over it.
    results: Option<Results>,
    _edits: Subscription,
}

impl EventEmitter<PageEvent> for SearchPage {}

impl SearchPage {
    // Without a query, the field waits for one.
    pub fn new(query: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = search_input(word_or(Word::Search, text::search::FIELD.get(), cx), cx);
        let edits = cx.subscribe_in(&input, window, |this, _, _: &Edited, window, cx| this.on_edit(window, cx));
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            input,
            length: 0,
            is_typing: query.is_none(),
            has_typed: false,
            suggestions: Suggestions::default(),
            results: None,
            _edits: edits,
        };
        match query {
            Some(query) => this.search(query.into(), None, cx),
            None => {
                focus(&this.input, window, cx);
                this.suggest(cx);
            }
        }
        this
    }

    fn text(&self, cx: &Context<Self>) -> SharedString {
        self.input.read(cx).text().clone()
    }

    fn set_text(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.length = text.len();
        self.input.update(cx, |input, cx| input.set_text(text, cx));
    }

    fn on_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let is_pasted = text.len() >= self.length + PASTED;
        self.length = text.len();
        if is_pasted && let Some(page) = Destination::at(&text) {
            return self.leave_for(page, window, cx);
        }
        self.suggest(cx);
    }

    // A link that was typed or pasted opens in place of a search.
    fn leave_for(&mut self, page: Destination, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        self.set_text(SharedString::default(), cx);
        self.suggest(cx);
        cx.emit(PageEvent::Go(page));
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = SharedString::from(self.text(cx).trim().to_owned());
        if query.is_empty() {
            return;
        }
        if let Some(page) = Destination::at(&query) {
            return self.leave_for(page, window, cx);
        }
        window.blur(cx);
        self.past(cx).add(&query, &self.backend);
        self.has_typed = true;
        self.search(query, None, cx);
    }

    fn past(&self, cx: &mut Context<Self>) -> PastSearches {
        PastSearches::beside(&Settings::file(cx), cx)
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_text(SharedString::default(), cx);
        self.type_again(window, cx);
    }

    fn type_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_typing = true;
        focus(&self.input, window, cx);
        self.suggest(cx);
        cx.notify();
    }

    // One step within the page: over the results back to them, and from the results to the field. Returns whether there
    // was one.
    pub fn has_step(&self) -> bool {
        self.results.is_some() && (self.is_typing || self.has_typed)
    }

    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match (self.is_typing, &self.results) {
            (true, Some(results)) => {
                let query = results.query.clone();
                window.blur(cx);
                self.is_typing = false;
                self.set_text(query, cx);
            }
            (false, Some(_)) if self.has_typed => {
                self.results = None;
                self.type_again(window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn render_bar(&self, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let back = icon_button("back", Icon::Back, text::common::BACK.get(), 24.0, theme).on_click(cx.listener(
            |this, _, window, cx| {
                if !this.go_back(window, cx) {
                    cx.emit(PageEvent::Leave);
                }
            },
        ));
        let field = search_field(&self.input, theme, Self::submit, Self::clear, cx);
        let bar = div().w_full().h(px(TOP_BAR)).flex().items_center().child(back);
        if self.is_typing {
            return bar.pr_3().child(field);
        }
        // Over the field, so that one tap is enough to type again.
        let cover = div()
            .id("type-again")
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .right(px(TOP_BAR))
            .occlude()
            .on_click(cx.listener(|this, _, window, cx| this.type_again(window, cx)));
        bar.child(div().relative().flex_1().min_w_0().flex().child(field).child(cover))
            .child(self.render_filters_button(theme, cx))
    }
}

impl Render for SearchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = page_insets(window);
        let theme = cx.global::<Theme>().clone();
        let body = match &self.results {
            Some(results) if !self.is_typing => results.feed.clone().into_any_element(),
            _ => {
                let below = window.keyboard().bottom.max(bar_height(window));
                self.render_suggestions(below, &theme, cx).into_any_element()
            }
        };
        div()
            .size_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(self.render_bar(&theme, cx))
            .child(div().flex_1().min_h_0().w_full().child(body))
    }
}
