use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::FilterGroup;
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, Theme};
use gpui::prelude::*;
use gpui::{App, Context, SharedString, Window, div, px, rgb};

use super::SearchPage;
use super::results::Results;
use crate::destination::PageEvent;
use crate::sheet::{Act, Entry, Menu};
use crate::top_bar::{TOP_BAR, icon_button};

// Guessed.
const DOT: f32 = 8.0;

impl SearchPage {
    pub(super) fn render_filters_button(&self, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let results = self.results.as_ref();
        let has_filters = results.is_some_and(|results| !results.filters.is_empty());
        let is_narrowed = results.is_some_and(Results::is_narrowed);
        let place = div().relative().flex_none().size(px(TOP_BAR));
        if !has_filters {
            return place;
        }
        place
            .child(
                icon_button("filters", Icon::Filters, word(Word::SearchFilters, cx), 24.0, theme)
                    .on_click(cx.listener(|this, _, _, cx| this.offer_filters(cx))),
            )
            .when(is_narrowed, |place| {
                place.child(div().absolute().top(px(DOT)).right(px(DOT)).size(px(DOT)).rounded_full().bg(rgb(BRAND)))
            })
    }

    fn offer_filters(&self, cx: &mut Context<Self>) {
        let Some(results) = &self.results else { return };
        let entries = results.filters.iter().enumerate().map(|(index, group)| {
            let this = cx.weak_entity();
            let act = move |_: &mut Window, cx: &mut App| {
                let this = this.clone();
                // The sheet that was pressed is still busy, and the next one takes its place.
                cx.defer(move |cx| {
                    let _ = this.update(cx, |this, cx| this.offer_group(index, cx));
                });
            };
            let entry = Entry::choice(group.name.clone(), false, Rc::new(act));
            entry.set_to(chosen(group).unwrap_or_else(|| text::search::ANY.get().into()))
        });
        let mut entries: Vec<_> = entries.collect();
        if results.is_narrowed() {
            entries.push(Entry::new(Icon::Close, text::search::CLEAR_FILTERS.get(), self.narrowing(None, cx)));
        }
        cx.emit(PageEvent::Menu(Menu { title: Some(word(Word::Filters, cx)), entries, ..Menu::default() }));
    }

    fn offer_group(&self, index: usize, cx: &mut Context<Self>) {
        let Some(group) = self.results.as_ref().and_then(|results| results.filters.get(index)) else { return };
        // One without params is on and can't be turned off, or doesn't go with the others.
        let filters = group.filters.iter().filter(|filter| filter.is_selected || filter.params.is_some());
        let entries = filters.map(|filter| {
            let act: Act = match &filter.params {
                Some(params) => self.narrowing(Some(params.clone()), cx),
                None => Rc::new(|_, _| {}),
            };
            Entry::choice(filter.name.clone(), filter.is_selected, act)
        });
        let menu = Menu { title: Some(group.name.clone().into()), entries: entries.collect(), ..Menu::default() };
        cx.emit(PageEvent::Menu(menu));
    }

    fn narrowing(&self, params: Option<String>, cx: &Context<Self>) -> Act {
        let this = cx.weak_entity();
        Rc::new(move |_, cx| {
            let _ = this.update(cx, |this, cx| this.narrow(params.clone(), cx));
        })
    }
}

// The names of what is on, of which a group can have several.
fn chosen(group: &FilterGroup) -> Option<SharedString> {
    let names: Vec<_> =
        group.filters.iter().filter(|filter| filter.is_selected).map(|filter| filter.name.as_str()).collect();
    (!names.is_empty()).then(|| names.join(", ").into())
}
