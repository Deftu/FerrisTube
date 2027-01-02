mod header;
mod promos;

use std::mem::take;

use ferristube_innertube::{CardSize, ExplorePage, Topic};
use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Subscription, Task, Window, div};
use log::Level;

use self::header::ExploreHeader;
use crate::autoscroll::Scroller;
use crate::backend::{Backend, unless_offline};
use crate::card_list::Spot;
use crate::feed_view::{FeedView, Outside, Retry};
use crate::navigation::PageEvent;
use crate::scrollbar::page_scrollbar;
use crate::shelf::{Filling, HasShelf, Shelf};

// The pages under "Explore" in the guide, and those of games.
pub struct ExploreView {
    backend: Backend,
    // The open one is last.
    pages: Shelf<OpenPage>,
}

struct OpenPage {
    page: ExplorePage,
    header: Entity<ExploreHeader>,
    feed: Entity<FeedView>,
    load: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<PageEvent> for ExploreView {}

impl HasShelf for ExploreView {
    fn filling(&self, _: &App) -> Filling {
        self.pages.filling(|_| true)
    }

    fn drop_page(&mut self, used: u64, _: &mut Context<Self>) {
        self.pages.drop_page(used);
    }
}

impl ExploreView {
    pub fn new(cx: &Context<Self>) -> Self {
        Self { backend: cx.global::<Backend>().clone(), pages: Shelf::default() }
    }

    // Keeps what is already there if the same one is opened again.
    pub fn open(&mut self, page: &ExplorePage, cx: &mut Context<Self>) {
        let is_known = |open: &OpenPage| open.page == *page || open.header.read(cx).is_at(page);
        let known = self.pages.iter().position(is_known);
        let is_same_page = self.pages.last().is_some_and(is_known);
        let has_header = !is_same_page && self.has_tab(page, cx);
        let open = match known {
            Some(index) => self.pages.remove(index),
            None => self.build(page, cx),
        };
        let feed = open.feed.read(cx);
        let is_waiting = known.is_none() || (open.load.is_none() && (feed.has_failed() || feed.is_empty()));
        if has_header {
            open.feed.update(cx, |feed, _| feed.enter());
        }
        self.pages.push(open);
        if is_waiting {
            self.load(cx);
        }
        cx.notify();
    }

    fn build(&self, page: &ExplorePage, cx: &mut Context<Self>) -> OpenPage {
        // Its tabs stay in place while another one loads.
        let around = self.pages.last().and_then(|open| open.header.read(cx).beside(page));
        let header = cx.new(|cx| ExploreHeader::new(page.topic(), around, cx));
        let feed = cx.new(|cx| {
            FeedView::new(Some(header.clone().into()), cx)
                .with_hiding(Spot::Elsewhere)
                .with_outside(outside(page))
                .with_public_videos()
        });
        let subscriptions = [
            cx.subscribe(&feed, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&feed, |this, _, _: &Retry, cx| this.load(cx)),
            // Two pages can share a button, and both hear of it.
            cx.subscribe(&header, |this, header, event: &PageEvent, cx| {
                if this.pages.last().is_some_and(|open| open.header == header) {
                    cx.emit(event.clone());
                }
            }),
        ];
        OpenPage { page: page.clone(), header, feed, load: None, _subscriptions: subscriptions }
    }

    // For when someone else is signed in, or nobody.
    pub fn forget(&mut self) {
        self.pages.clear();
    }

    // Whether the page is a tab of the one on screen, so that only what is below its header changes.
    pub fn has_tab(&self, page: &ExplorePage, cx: &App) -> bool {
        self.pages.last().is_some_and(|open| open.page == *page || open.header.read(cx).beside(page).is_some())
    }

    pub fn is_waiting(&self, cx: &App) -> bool {
        self.pages.last().is_none_or(|open| open.feed.read(cx).is_waiting())
    }

    pub fn title<'a>(&'a self, cx: &'a App) -> Option<&'a str> {
        self.pages.last()?.header.read(cx).title()
    }

    pub fn scroller(&self, cx: &App) -> Option<Scroller> {
        self.pages.last()?.feed.read(cx).scroller()
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.pages.last_mut() else { return };
        open.feed.update(cx, |feed, cx| feed.set(None, cx));
        let (youtube, page) = (self.backend.youtube.clone(), open.page.clone());
        let found = self.backend.run({
            let page = page.clone();
            async move { youtube.explore(&page).await }
        });
        open.load = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                let Some(open) = this.pages.iter_mut().find(|open| open.page == page) else { return };
                open.load = None;
                match found {
                    Ok(mut found) => {
                        let feed = take(&mut found.feed);
                        let is_dense = feed.sections.first().is_some_and(|section| section.size == CardSize::Dense);
                        open.header.update(cx, |header, cx| header.set(found, is_dense, cx));
                        open.feed.update(cx, |view, cx| view.set(Some(feed), cx));
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "a page to explore didn't load: {error:#}");
                        open.feed.update(cx, FeedView::fail);
                    }
                }
                cx.notify();
            });
        }));
    }
}

// What stands on a page without anything that the app can show.
fn outside(page: &ExplorePage) -> Outside {
    let (title, text) = match page.topic() {
        Some(Topic::Memberships) => (
            "No memberships to show",
            "Channels that you're a member of would be here. You can join and manage them in your browser.",
        ),
        _ => ("Nothing to show here", "FerrisTube can't show this page. Your browser can."),
    };
    Outside { title: title.into(), text: text.into(), url: page.url().into() }
}

impl Render for ExploreView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().relative().size_full();
        let Some(open) = self.pages.last() else { return page };
        page.child(open.feed.clone())
            .children(open.feed.read(cx).scroller().and_then(|scroller| page_scrollbar(&scroller, cx)))
    }
}
