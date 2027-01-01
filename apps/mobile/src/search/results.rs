use std::mem::take;

use ferristube_backend::unless_offline;
use ferristube_innertube::FilterGroup;
use ferristube_tidy::Spot;
use gpui::prelude::*;
use gpui::{Context, Entity, SharedString, Subscription, Task};
use log::Level;

use super::SearchPage;
use super::correction::{Corrected, Corrections};
use crate::destination::PageEvent;
use crate::feed_view::{FeedEvent, FeedView, Kind, feed_of};

// What a search found, and what it was narrowed down to.
pub struct Results {
    pub query: SharedString,
    // What YouTube calls the filters that are on.
    pub params: Option<String>,
    pub filters: Vec<FilterGroup>,
    pub feed: Entity<FeedView>,
    corrections: Entity<Corrections>,
    load: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

impl Results {
    pub fn is_narrowed(&self) -> bool {
        self.params.as_ref().is_some_and(|params| !params.is_empty())
    }
}

impl SearchPage {
    pub(super) fn search(&mut self, query: SharedString, params: Option<String>, cx: &mut Context<Self>) {
        self.is_typing = false;
        self.set_text(query.clone(), cx);
        let corrections = cx.new(|_| Corrections::default());
        let feed = cx.new(|cx| FeedView::new(Kind::Search, Some(corrections.clone().into()), cx).at(Spot::Search, cx));
        let subscriptions = [
            cx.subscribe(&feed, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&feed, |this, _, event: &FeedEvent, cx| {
                if matches!(event, FeedEvent::Retry) {
                    this.load(cx);
                }
            }),
            cx.subscribe(&corrections, |this, _, Corrected { query, params }, cx| {
                this.search(query.clone(), params.clone(), cx);
            }),
        ];
        self.results = Some(Results {
            query,
            params,
            filters: Vec::new(),
            feed,
            corrections,
            load: None,
            _subscriptions: subscriptions,
        });
        self.load(cx);
    }

    // The filters stay, so that they can be changed again even if nothing comes back.
    pub(super) fn narrow(&mut self, params: Option<String>, cx: &mut Context<Self>) {
        if let Some(results) = &mut self.results {
            results.params = params;
            results.feed.update(cx, FeedView::wait);
            self.load(cx);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(results) = &mut self.results else { return };
        let (youtube, query, params) = (self.backend.youtube.clone(), results.query.clone(), results.params.clone());
        let found = self.backend.run(async move { youtube.search(&query, params.as_deref()).await });
        results.load = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                let Some(results) = &mut this.results else { return };
                match found {
                    Ok(mut found) => {
                        if !found.filters.is_empty() {
                            results.filters = take(&mut found.filters);
                        }
                        let correction = found.correction.take();
                        results.corrections.update(cx, |corrections, cx| corrections.set(correction, cx));
                        results.feed.update(cx, |feed, cx| {
                            feed.header_changed();
                            feed.set(feed_of(found), cx);
                        });
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the search didn't load: {error:#}");
                        results.feed.update(cx, FeedView::fail);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}
