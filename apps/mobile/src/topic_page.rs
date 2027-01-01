use std::mem::take;

use ferristube_backend::{Backend, unless_offline};
use ferristube_innertube::{Explore, ExplorePage};
use ferristube_tidy::Spot;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, ScrollHandle, SharedString, Subscription, Task, Window, div, px};
use log::Level;

use crate::chips::chips;
use crate::destination::PageEvent;
use crate::feed_view::{FeedEvent, FeedView, Kind};
use crate::top_bar::title_bar;
use crate::wide::page_insets;

// The videos with a hashtag, or about a topic such as music.
pub struct TopicPage {
    backend: Backend,
    page: ExplorePage,
    title: SharedString,
    // How many videos and channels there are.
    details: Option<SharedString>,
    tabs: Vec<(SharedString, ExplorePage)>,
    chosen: usize,
    scroll: ScrollHandle,
    feed: Entity<FeedView>,
    load: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PageEvent> for TopicPage {}

impl TopicPage {
    pub fn new(page: ExplorePage, cx: &mut Context<Self>) -> Self {
        let feed = cx.new(|cx| FeedView::new(Kind::Wide, None, cx).at(Spot::Elsewhere, cx));
        let subscriptions = [
            cx.subscribe(&feed, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&feed, |this, _, event: &FeedEvent, cx| {
                if matches!(event, FeedEvent::Retry) {
                    this.load(cx);
                }
            }),
        ];
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            title: page.hashtag_name().unwrap_or_default().into(),
            page,
            details: None,
            tabs: Vec::new(),
            chosen: 0,
            scroll: ScrollHandle::new(),
            feed,
            load: None,
            _subscriptions: subscriptions,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let (youtube, page) = (self.backend.youtube.clone(), self.page.clone());
        let found = self.backend.run(async move { youtube.explore(&page).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(found) => this.set(found, cx),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "a topic didn't load: {error:#}");
                        this.feed.update(cx, FeedView::fail);
                    }
                }
                cx.notify();
            });
        }));
    }

    fn set(&mut self, mut found: Explore, cx: &mut Context<Self>) {
        if let Some(title) = found.title {
            self.title = title.into();
        }
        self.details = found.details.map(Into::into);
        if !found.tabs.is_empty() {
            self.chosen = found.tabs.iter().position(|tab| tab.is_selected).unwrap_or(0);
            self.tabs = found.tabs.into_iter().map(|tab| (tab.name.into(), tab.page)).collect();
        }
        let feed = take(&mut found.feed);
        self.feed.update(cx, |view, cx| view.set(feed, cx));
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((_, page)) = self.tabs.get(index).filter(|_| index != self.chosen) else { return };
        self.page = page.clone();
        self.chosen = index;
        self.feed.update(cx, FeedView::wait);
        self.load(cx);
        cx.notify();
    }
}

impl Render for TopicPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = page_insets(window);
        let theme = cx.global::<Theme>().clone();
        let (leaver, chooser) = (cx.weak_entity(), cx.weak_entity());
        let bar = title_bar(self.title.clone(), &theme, move |_, cx| {
            let _ = leaver.update(cx, |_, cx| cx.emit(PageEvent::Leave));
        });
        let tabs = (self.tabs.len() > 1).then(|| {
            let names = self.tabs.iter().map(|(name, _)| name.clone());
            chips(names, self.chosen, &self.scroll, &theme, move |index, _, cx| {
                let _ = chooser.update(cx, |this, cx| this.choose(index, cx));
            })
        });
        div()
            .size_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(bar)
            .children(self.details.clone().map(|details| {
                div().px_3().pb_2().truncate().text_size(px(12.0)).text_color(theme.text_secondary).child(details)
            }))
            .children(tabs)
            .child(div().flex_1().min_h_0().w_full().child(self.feed.clone()))
    }
}
