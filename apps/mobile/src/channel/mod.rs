mod about;
mod header;

use std::mem::take;

use ferristube_backend::{Backend, Word, unless_offline, word_or};
use ferristube_innertube::ChannelPage as Found;
use ferristube_text as text;
use ferristube_tidy::Spot;
use ferristube_ui::icons::Icon;
use ferristube_ui::text_input::TextInput;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    Context, Div, Entity, EventEmitter, FontWeight, Hsla, Pixels, SharedString, Stateful, StyleRefinement,
    Subscription, Task, Window, div, px, unread,
};
use log::Level;

use self::about::About;
use self::header::{ChannelHeader, HeaderEvent};
use crate::destination::PageEvent;
use crate::feed_view::{FeedEvent, FeedView, Kind};
use crate::field::{focus, search_field, search_input};
use crate::shared_page::offer_page;
use crate::top_bar::{TOP_BAR, icon_button};
use crate::trailer::Trailer;
use crate::wide::{page_insets, rail};

const MAX_TABS: usize = 4;
// From here on, the bar says whose page it is.
const NAME_AFTER: Pixels = px(110.0);
// Of the dark circle behind a button on the banner.
const CIRCLE: f32 = 40.0;

pub struct ChannelPage {
    backend: Backend,
    // As it was asked for, which can be a handle, until something has loaded.
    id: String,
    name: Option<SharedString>,
    // For `YouTube::search_channel`.
    search: Option<String>,
    header: Entity<ChannelHeader>,
    // The open one is last.
    tabs: Vec<OpenTab>,
    about: About,
    // Open while the person searches this channel.
    field: Option<(Entity<TextInput>, Subscription)>,
    _header: [Subscription; 2],
}

#[derive(Clone, PartialEq, Eq)]
enum Shown {
    // Nothing for the one that the channel opens with.
    Tab(Option<String>),
    Search(String),
}

struct OpenTab {
    shown: Shown,
    feed: Entity<FeedView>,
    // Another one than the tab opens with.
    order: Option<String>,
    load: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<PageEvent> for ChannelPage {}

impl ChannelPage {
    pub fn new(id: String, tab: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let header = cx.new(|_| ChannelHeader::new());
        let passed = cx.subscribe(&header, |_, _, event: &PageEvent, cx| cx.emit(event.clone()));
        let events = cx.subscribe_in(&header, window, |this, _, event: &HeaderEvent, window, cx| match event {
            HeaderEvent::Tab(tab) => {
                if this.field.take().is_some() {
                    window.blur(cx);
                }
                this.show(Shown::Tab(tab.clone()), cx);
            }
            HeaderEvent::About => this.open_about(cx),
        });
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            id,
            name: None,
            search: None,
            header,
            tabs: Vec::new(),
            about: About::new(),
            field: None,
            _header: [events, passed],
        };
        this.show(Shown::Tab(tab), cx);
        this
    }

    fn show(&mut self, shown: Shown, cx: &mut Context<Self>) {
        // Below a header that has gone up, the next tab begins at its top.
        let place = self.tabs.last().map(|open| open.feed.read(cx).scrolled());
        self.header.update(cx, |header, cx| match &shown {
            Shown::Tab(tab) => header.select(tab.clone(), false, cx),
            Shown::Search(_) => header.select(None, true, cx),
        });
        let known = self.tabs.iter().position(|open| open.shown == shown);
        let is_open = known.is_some_and(|known| known + 1 == self.tabs.len());
        if is_open {
            self.tabs.iter().for_each(|open| open.feed.read(cx).go_up());
            return cx.notify();
        }
        let is_new = known.is_none();
        let open = match known {
            Some(known) => self.tabs.remove(known),
            None => self.open_tab(shown, cx),
        };
        if let Some(place) = place {
            let tabs_top = self.header.read(cx).tabs_top();
            open.feed.read(cx).scroll_header(place.map_or(tabs_top, |place| place.min(tabs_top)));
        }
        if self.tabs.len() == MAX_TABS {
            self.tabs.remove(0);
        }
        self.tabs.push(open);
        if is_new {
            self.load(cx);
        }
        cx.notify();
    }

    fn open_tab(&self, shown: Shown, cx: &mut Context<Self>) -> OpenTab {
        let header = self.header.clone().into();
        let feed = cx.new(|cx| FeedView::new(Kind::Small, Some(header), cx).at(Spot::Channel, cx));
        let subscriptions = [
            cx.observe(&feed, |_, _, cx| cx.notify()),
            cx.subscribe(&feed, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&feed, |this, feed, event: &FeedEvent, cx| {
                if let Some(open) = this.tabs.iter_mut().find(|open| open.feed == feed)
                    && let FeedEvent::Reorder(params) = event
                {
                    open.order = Some(params.clone());
                }
                this.load(cx);
            }),
        ];
        OpenTab { shown, feed, order: None, load: None, _subscriptions: subscriptions }
    }

    // The tab that is open.
    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.tabs.last_mut() else { return };
        let (youtube, id, search) = (self.backend.youtube.clone(), self.id.clone(), self.search.clone());
        let (shown, order) = (open.shown.clone(), open.order.clone());
        let page = self.backend.run(async move {
            match shown {
                Shown::Tab(params) => youtube.channel(&id, order.or(params).as_deref()).await,
                Shown::Search(query) => youtube.search_channel(&id, search.as_deref(), &query).await,
            }
        });
        let feed = open.feed.clone();
        open.load = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| {
                let Some(index) = this.tabs.iter().position(|open| open.feed == feed) else { return };
                match page {
                    Ok(page) => this.set(index, page, cx),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the channel didn't load: {error:#}");
                        feed.update(cx, FeedView::fail);
                    }
                }
                cx.notify();
            });
        }));
    }

    fn set(&mut self, index: usize, mut page: Found, cx: &mut Context<Self>) {
        let Some(open) = self.tabs.get(index) else { return };
        let found = take(&mut page.feed);
        let (is_sorted, is_first) = (open.order.is_some(), open.shown == Shown::Tab(None));
        open.feed.update(cx, |feed, cx| if is_sorted { feed.refill(found, cx) } else { feed.set(found, cx) });
        if self.name.is_some() || page.name.is_empty() {
            return;
        }
        self.header.update(cx, |header, cx| header.set(&page, is_first, cx));
        self.id = page.id;
        self.name = Some(page.name.into());
        self.search = page.search;
        self.about.description = page.description.map(Into::into);
        self.about.token = page.about;
        // The first tab can have been asked for in another way.
        let header = self.header.read(cx);
        for open in &mut self.tabs {
            if let Shown::Tab(tab) = &mut open.shown {
                *tab = header.tab_key(tab.take());
            }
            open.feed.read(cx).header_changed();
        }
    }

    // One step within the page. Returns whether there was one.
    pub fn has_step(&self) -> bool {
        self.about.panel.is_open() || self.field.is_some()
    }

    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.about.panel.is_open() {
            self.about.panel.close(cx);
        } else if self.field.take().is_some() {
            window.blur(cx);
            // Back to the tab that the search began on.
            if matches!(self.tabs.last(), Some(open) if matches!(open.shown, Shown::Search(_))) {
                self.tabs.retain(|open| matches!(open.shown, Shown::Tab(_)));
                let tab = self.tabs.last().and_then(|open| match &open.shown {
                    Shown::Tab(tab) => tab.clone(),
                    Shown::Search(_) => None,
                });
                self.header.update(cx, |header, cx| header.select(tab, false, cx));
                if self.tabs.is_empty() {
                    self.show(Shown::Tab(None), cx);
                }
            }
        } else {
            return false;
        }
        cx.notify();
        true
    }

    // For the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        if self.about.panel.is_open() {
            self.about.panel.lean(share);
            cx.notify();
        }
    }

    // It's out of sight.
    pub fn rest(&mut self, cx: &mut Context<Self>) {
        for open in &self.tabs {
            let trailers: Vec<_> = open.feed.read(cx).trailers().cloned().collect();
            trailers.iter().for_each(|trailer| trailer.update(cx, Trailer::end));
        }
    }

    fn start_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = match &self.name {
            Some(name) => text::channel::search_in(name).into(),
            None => text::channel::SEARCH.get().into(),
        };
        let field = search_input(words, cx);
        // The button that empties it comes and goes with its text.
        let changes = cx.observe(&field, |_, _, cx| cx.notify());
        focus(&field, window, cx);
        self.field = Some((field, changes));
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.field.as_ref().map(|(field, _)| field.read(cx).text().trim().to_owned()).unwrap_or_default();
        if query.is_empty() {
            return;
        }
        window.blur(cx);
        self.tabs.retain(|open| matches!(open.shown, Shown::Tab(_)));
        self.show(Shown::Search(query), cx);
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((field, _)) = &self.field {
            let field = field.clone();
            field.update(cx, |field, cx| field.set_text("", cx));
            focus(&field, window, cx);
        }
    }

    fn render_bar(&self, is_named: bool, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let round = |button: Stateful<Div>| match is_named {
            true => button,
            false => {
                button.size(px(CIRCLE)).mx(px((TOP_BAR - CIRCLE) / 2.0)).bg(Hsla::from(theme.background).opacity(0.5))
            }
        };
        let back = round(icon_button("back", Icon::Back, text::common::BACK.get(), 24.0, theme)).on_click(cx.listener(
            |this, _, window, cx| {
                if !this.go_back(window, cx) {
                    cx.emit(PageEvent::Leave);
                }
            },
        ));
        let bar = div().flex_none().w_full().h(px(TOP_BAR)).flex().items_center().child(back);
        if let Some((field, _)) = &self.field {
            return bar.pr_3().child(search_field(field, theme, Self::submit, Self::clear, cx));
        }
        let name = self.name.clone().filter(|_| is_named);
        let title = div().flex_1().min_w_0().truncate().text_size(px(18.0)).font_weight(FontWeight::MEDIUM);
        bar.child(title.children(name))
            .child(
                round(icon_button(
                    "search-channel",
                    Icon::SearchLight,
                    word_or(Word::Search, text::channel::SEARCH.get(), cx),
                    24.0,
                    theme,
                ))
                .on_click(cx.listener(|this, _, window, cx| this.start_search(window, cx))),
            )
            .child(
                round(icon_button(
                    "page-menu",
                    Icon::More,
                    word_or(Word::MoreActions, text::common::MORE.get(), cx),
                    24.0,
                    theme,
                ))
                .on_click(cx.listener(|this, _, _, cx| {
                    let path = if this.id.starts_with("UC") { format!("channel/{}", this.id) } else { this.id.clone() };
                    let name = this.name.clone().unwrap_or_default();
                    offer_page(name, format!("https://www.youtube.com/{path}"), cx);
                })),
            )
    }
}

impl Render for ChannelPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = page_insets(window);
        // What lies over the list has to keep clear of the tabs by itself.
        let beside = rail(window);
        let theme = cx.global::<Theme>().clone();
        let Some(open) = self.tabs.last() else { return div() };
        let scrolled = open.feed.read(cx).scrolled();
        let bar = safe.top + px(TOP_BAR);
        let tabs_top = self.header.read(cx).tabs_top();
        let is_pinned = self.name.is_some() && scrolled.is_none_or(|scrolled| scrolled > tabs_top);
        let is_named = self.field.is_some() || scrolled.is_none_or(|scrolled| scrolled > NAME_AFTER);
        let tabs = is_pinned.then(|| {
            let tabs = self.header.update(cx, |header, cx| header.render_tabs(true, &theme, cx).into_any_element());
            div().absolute().top(bar).left(beside).right_0().occlude().child(tabs)
        });
        let feed = open.feed.clone().cached(StyleRefinement::default().size_full());
        // The banner lies behind the buttons, until the name takes its place.
        let above = div().absolute().top_0().left(beside).right_0().pt(safe.top);
        let above = above.when(is_named, |above| above.occlude().bg(theme.background));
        let above = above.child(self.render_bar(is_named, &theme, cx));
        let about = div().absolute().top(bar).bottom_0().left(beside).right_0();
        div()
            .relative()
            .size_full()
            .pl(safe.left)
            .pr(safe.right)
            .bg(theme.background)
            .child(unread(feed, self.about.panel.is_open()))
            .children(tabs.map(|tabs| unread(tabs, self.about.panel.is_open())))
            .child(above)
            .children(self.render_about(window, cx).map(|panel| about.child(panel)))
    }
}
