use std::rc::Rc;

use anyhow::Result;
use ferristube_backend::Backend;
use ferristube_innertube::{Card, FeedKind, PageLink, YouTube};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, EventEmitter, FontWeight, ListAlignment, ListScrollEvent, ListState, SharedString, Task,
    Window, div, list, px,
};

use crate::small_row::{small_row, waiting_small_row};
use crate::soon::{message, wide_button};
use crate::tabs::bar_height;
use crate::top_bar::title_bar;
use crate::video::Video;

const OVERDRAW: f32 = 800.0;
// This many lines before the end, more is asked for.
const EARLY: usize = 8;
const HEADING: f32 = 48.0;
// The small player mustn't cover the last video for good.
const LAST_SPACE: f32 = 140.0;

// One of the person's lists.
#[derive(Clone)]
pub enum Listing {
    History,
    Playlists,
    Playlist { id: String, title: SharedString },
}

impl Listing {
    // `title` is what the link to it says.
    pub fn of(link: &PageLink, title: SharedString) -> Option<Self> {
        match link {
            PageLink::Feed(FeedKind::History) => Some(Self::History),
            PageLink::Feed(FeedKind::Playlists) => Some(Self::Playlists),
            PageLink::Playlist(id) => Some(Self::Playlist { id: id.clone(), title }),
            _ => None,
        }
    }

    fn title(&self) -> SharedString {
        match self {
            Self::History => "History".into(),
            Self::Playlists => "Playlists".into(),
            Self::Playlist { title, .. } => title.clone(),
        }
    }

    // From the start, or from where `next` goes on.
    async fn load(self, youtube: &YouTube, next: Option<String>) -> Result<Found> {
        let feed = match (self, next) {
            (Self::Playlist { id, .. }, next) => {
                let playlist = match next {
                    Some(token) => youtube.more_playlist(&id, &token).await?,
                    None => youtube.playlist(&id, None).await?,
                };
                let cards = playlist.videos.into_iter().map(|row| Card::Video(row.video)).collect();
                return Ok(Found { sections: vec![(None, cards)], next: playlist.next });
            }
            (_, Some(token)) => youtube.more_feed(&token).await?,
            (Self::History, None) => youtube.feed(FeedKind::History).await?,
            (Self::Playlists, None) => youtube.feed(FeedKind::Playlists).await?,
        };
        let sections = feed.sections.into_iter().map(|section| (section.title, section.cards)).collect();
        Ok(Found { sections, next: feed.next })
    }
}

struct Found {
    sections: Vec<(Option<String>, Vec<Card>)>,
    next: Option<String>,
}

pub enum ListPageEvent {
    Open(Rc<Video>),
    Menu(Rc<Video>),
    Go(Listing),
    Back,
}

enum Line {
    Heading(SharedString),
    Video(Rc<Video>),
    Playlist { video: Rc<Video>, listing: Listing },
}

pub struct ListPage {
    backend: Backend,
    listing: Listing,
    lines: Vec<Line>,
    // The last line is what comes after the others.
    list: ListState,
    next: Option<String>,
    has_failed: bool,
    load: Option<Task<()>>,
}

impl EventEmitter<ListPageEvent> for ListPage {}

impl ListPage {
    pub fn new(listing: Listing, cx: &mut Context<Self>) -> Self {
        let list = ListState::new(1, ListAlignment::Top, px(OVERDRAW));
        let this = cx.weak_entity();
        list.set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
            if event.visible_range.end + EARLY >= event.count {
                let _ = this.update(cx, |this, cx| {
                    if this.next.is_some() && !this.has_failed {
                        this.load(cx);
                    }
                });
            }
        });
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            listing,
            lines: Vec::new(),
            list,
            next: None,
            has_failed: false,
            load: None,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.load.is_some() {
            return;
        }
        self.has_failed = false;
        let (youtube, listing, next) = (self.backend.youtube.clone(), self.listing.clone(), self.next.clone());
        let found = self.backend.run(async move { listing.load(&youtube, next).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match found {
                    Ok(found) => {
                        this.next = found.next;
                        this.add(found.sections);
                    }
                    Err(error) => {
                        log::warn!("a list didn't load: {error:#}");
                        this.has_failed = true;
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn add(&mut self, sections: Vec<(Option<String>, Vec<Card>)>) {
        let old = self.lines.len();
        for (title, cards) in sections {
            self.lines.extend(title.map(|title| Line::Heading(title.into())));
            self.lines.extend(cards.into_iter().filter_map(|card| match card {
                Card::Video(video) => Some(Line::Video(Rc::new(video.into()))),
                Card::Short(short) => Some(Line::Video(Rc::new(short.into()))),
                Card::Playlist(playlist) => {
                    let listing = Listing::Playlist { id: playlist.id.clone(), title: playlist.title.clone().into() };
                    Some(Line::Playlist { video: Rc::new(playlist.into()), listing })
                }
                _ => None,
            }));
        }
        self.list.splice(old..old, self.lines.len() - old);
    }

    fn render_line(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>();
        let (video, listing) = match self.lines.get(index) {
            None => return self.render_end(theme, cx),
            Some(Line::Heading(title)) => {
                let title = div().truncate().text_size(px(16.0)).font_weight(FontWeight::BOLD).child(title.clone());
                return div().h(px(HEADING)).px_3().flex().items_center().child(title).into_any_element();
            }
            Some(Line::Video(video)) => (video, None),
            Some(Line::Playlist { video, listing }) => (video, Some(listing.clone())),
        };
        let (opener, asker) = (cx.weak_entity(), cx.weak_entity());
        let ask = move |video: &Rc<Video>, _: &mut Window, cx: &mut App| {
            let _ = asker.update(cx, |_, cx| cx.emit(ListPageEvent::Menu(video.clone())));
        };
        let ask = listing.is_none().then_some(ask);
        let open = move |video: &Rc<Video>, _: &mut Window, cx: &mut App| {
            let event = listing.clone().map_or_else(|| ListPageEvent::Open(video.clone()), ListPageEvent::Go);
            let _ = opener.update(cx, |_, cx| cx.emit(event));
        };
        small_row(index, video, theme, open, ask, cx).into_any_element()
    }

    fn render_end(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let end = div().w_full().pb(px(LAST_SPACE));
        if self.has_failed {
            let again =
                wide_button("try-again", "Try again", theme).on_click(cx.listener(|this, _, _, cx| this.load(cx)));
            let text = "Something went wrong. Check your connection and try again.";
            let text = div().w_full().text_center().text_size(px(14.0)).line_height(px(20.0)).child(text);
            return end.p_6().flex().flex_col().items_center().gap_4().child(text).child(again).into_any_element();
        }
        let count = match (self.load.is_some(), self.next.is_some()) {
            (true, _) if self.lines.is_empty() => 6,
            (true, _) | (_, true) => 1,
            _ => 0,
        };
        end.children((0..count).map(|_| waiting_small_row(theme))).into_any_element()
    }
}

impl Render for ListPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = window.insets().safe_area;
        let theme = cx.global::<Theme>().clone();
        let leaver = cx.weak_entity();
        let bar = title_bar(self.listing.title(), &theme, move |_, cx| {
            let _ = leaver.update(cx, |_, cx| cx.emit(ListPageEvent::Back));
        });
        let is_empty = self.lines.is_empty() && self.load.is_none() && !self.has_failed;
        let page = if is_empty {
            message(None, "There's nothing here yet".into(), None, &theme).pb(bar_height(window)).into_any_element()
        } else {
            let lines = cx.processor(|this, index: usize, _, cx| this.render_line(index, cx));
            list(self.list.clone(), lines).size_full().pb(bar_height(window)).into_any_element()
        };
        div()
            .size_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(bar)
            .child(div().flex_1().min_h_0().w_full().child(page))
    }
}
