mod actions;
mod chapters;
mod comment;
mod comments;
mod course;
mod deeds;
mod description;
mod details;
mod info_cards;
mod live;
mod notes;
mod panel;
mod playing;
mod related;
mod replies;
mod room;
mod saved;
mod sections;
mod transcript;
mod writing;

use std::cell::Cell;
use std::mem::take;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use ferristube_backend::downloads::is_unreachable;
use ferristube_backend::{Backend, DislikeCount, KnownWords, LeftOff, unless_offline};
use ferristube_innertube::{Card, Chapter, LikeStatus, Related, Target, Watch as Found};
use ferristube_text as text;
use ferristube_tidy::{Listed, Part, Sieve, Sifted, Spot};
use ferristube_ui::Replays;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FontWeight, ListAlignment, ListScrollEvent, ListState,
    Pixels, Point, Role, ScrollHandle, SharedString, Subscription, Task, Window, div, list, px, unread,
};
use log::Level;

pub use self::comments::{Comments, CommentsEvent};
use self::course::Course;
use self::details::Details;
use self::info_cards::InfoCards;
pub use self::live::{Covered, emoji_grid};
use self::live::{LiveChat, LiveClock};
use self::notes::Note;
use self::panel::{Panel, PanelKind};
use self::related::Filters;
use self::sections::Sections;
use self::transcript::Transcript;
use crate::account::Deed;
use crate::destination::{Destination, PageEvent};
use crate::downloads::DownloadList;
use crate::drafts::Writing;
use crate::letters::Grows;
use crate::not_for_me::{OnChange, gone_card};
use crate::piece::{Piece, filled};
use crate::press::Touchable;
use crate::rating::count_dislikes;
use crate::sheet::Menu;
use crate::shorts_shelf::hider;
use crate::small_row::{narrow_row, waiting_small_row};
use crate::stand::Stand;
use crate::subscribe_button::{Shape, SubscribeButton};
use crate::tools::{Tools, hides};
use crate::user_extensions::Cards;
use crate::video::{InPlaylist, Video, first_of};
use crate::video_row::{video_row, waiting_row};
use crate::wide::{Beside, Grid, is_large};

// Drawn past the edges, so that a thrown list has its pictures in time.
const OVERDRAW: f32 = 800.0;
// This many videos before the end, more are asked for.
const EARLY: usize = 4;
const LAST_SPACE: f32 = 24.0;

pub enum WatchEvent {
    Loaded,
    Open { video: Rc<Video>, start: f64 },
    // To another page.
    Go(Destination),
    Seek(f64),
    // The chapter that begins there, or no longer.
    Repeat(f64),
    Say(SharedString),
    Menu(Menu),
    // In place of the one with the same id, if that's still open.
    Renew(Menu),
    Needs(Deed),
    Write(Box<Writing>),
    // Something opened over the page or closed, which decides what the back button does.
    PanelMoved,
}

// What is below the video.
pub struct Watch {
    backend: Backend,
    video: Option<Rc<Video>>,
    details: Option<Details>,
    course: Option<Course>,
    // It shows what was downloaded.
    is_saved: bool,
    // What the button for downloading says.
    download: Option<(Icon, SharedString)>,
    has_failed: bool,
    dislikes: Option<DislikeCount>,
    // The last thumb that was pressed, and when.
    rated: Option<(LikeStatus, Duration)>,
    // Nothing for a video by several channels.
    subscribe_button: Option<(Entity<SubscribeButton>, Subscription)>,
    comment_count: Option<SharedString>,
    up_next: Option<(Rc<Video>, Option<u32>)>,
    sieve: Sieve,
    related: Sifted<Rc<Video>>,
    filters: Filters,
    next: Option<String>,
    has_more_failed: bool,
    // Its first line is everything about the video, and its last one is what comes after the related videos.
    list: ListState,
    // Above that first line, for a video that is taller than usual.
    room: Pixels,
    // Whether the finger that scrolls came down on the page.
    is_scrolled: Rc<Cell<bool>>,
    comments: Entity<Comments>,
    chat: Entity<LiveChat>,
    cards: Entity<Cards>,
    live: LiveClock,
    panel: Panel,
    // With this, the other videos and the panel are beside the one that plays, and the rest is below it.
    beside: Option<Beside>,
    about_scroll: ScrollHandle,
    // How many related videos stand side by side.
    columns: usize,
    stand: Stand,
    // All stay as they were drawn while the panel moves.
    about_part: Entity<Piece<Self>>,
    page_part: Entity<Piece<Self>>,
    panel_part: Entity<Piece<Self>>,
    transcript: Transcript,
    sections: Sections,
    info_cards: InfoCards,
    notes: Vec<Note>,
    // YouTube only has the form for it on its website.
    can_report: bool,
    // The start of the chapter that the player repeats.
    repeated: Option<f64>,
    // Whether a light behind it shows.
    is_seen_through: bool,
    load: Option<Task<()>>,
    more: Option<Task<()>>,
    votes: Option<Task<()>>,
    // Asks for the playlists.
    saving: Option<Task<()>>,
    _subscriptions: [Subscription; 5],
}

impl EventEmitter<WatchEvent> for Watch {}

impl Watch {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = ListState::new(2, ListAlignment::Top, px(OVERDRAW));
        let (this, stand) = (cx.weak_entity(), Stand::default());
        let scrolled = stand.clone();
        list.set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
            scrolled.forget();
            if event.visible_range.end + EARLY >= event.count {
                let _ = this.update(cx, Self::load_more);
            }
        });
        let comments = cx.new(Comments::new);
        let subscription = cx.subscribe(&comments, |this, _, event, cx| match event {
            CommentsEvent::Changed => {
                this.comment_count = this.comments.read(cx).count();
                this.list.remeasure_items(0..1);
                cx.notify();
            }
            CommentsEvent::Follow(target) => this.follow(target, cx),
            CommentsEvent::Say(text) => cx.emit(WatchEvent::Say(text.clone())),
            CommentsEvent::Needs(deed) => cx.emit(WatchEvent::Needs(*deed)),
            CommentsEvent::Menu(menu) => cx.emit(WatchEvent::Menu(menu.clone())),
            CommentsEvent::Write(writing) => cx.emit(WatchEvent::Write(writing.clone())),
            CommentsEvent::Retry => this.load(cx),
        });
        let chat = cx.new(LiveChat::new);
        let cards = cx.new(Cards::new);
        // They can grow while the page is scrolled past them.
        cx.observe(&cards, |this, _, _| this.list.remeasure_items(0..1)).detach();
        cx.observe_global::<KnownWords>(|this, cx| {
            if let Some(course) = &mut this.course {
                course.arrange();
                cx.notify();
            }
        })
        .detach();
        let chat_events = cx.subscribe(&chat, |this, _, event, cx| this.on_chat(event, cx));
        Self {
            backend: cx.global::<Backend>().clone(),
            video: None,
            details: None,
            course: None,
            is_saved: false,
            download: None,
            has_failed: false,
            dislikes: None,
            rated: None,
            subscribe_button: None,
            comment_count: None,
            up_next: None,
            sieve: Sieve::new(Spot::Related),
            related: Sifted::default(),
            filters: Filters::default(),
            next: None,
            has_more_failed: false,
            list,
            room: px(0.0),
            is_scrolled: Rc::default(),
            comments,
            chat,
            cards,
            live: LiveClock::default(),
            panel: Panel::default(),
            beside: None,
            about_scroll: ScrollHandle::new(),
            columns: 1,
            stand,
            about_part: Piece::new(Self::render_about_video, cx),
            page_part: Piece::new(Self::render_list, cx),
            panel_part: Piece::new(Self::render_panel_body, cx),
            transcript: Transcript::new(cx),
            sections: Sections::default(),
            info_cards: InfoCards::default(),
            notes: Vec::new(),
            can_report: false,
            repeated: None,
            is_seen_through: false,
            load: None,
            more: None,
            votes: None,
            saving: None,
            _subscriptions: [
                subscription,
                chat_events,
                cx.observe_global::<Tools>(Self::follow_tools),
                Tools::redraw_with_brandings(cx),
                cx.observe(&DownloadList::of(cx), |this, _, cx| this.follow_download(cx)),
            ],
        }
    }

    fn follow_tools(&mut self, cx: &mut Context<Self>) {
        let has_dislikes = cx.global::<Tools>().has_dislikes();
        if has_dislikes != (self.dislikes.is_some() || self.votes.is_some()) {
            self.load_votes(cx);
        }
        if self.sieve.renew(cx.global::<Tools>().tidy()) {
            self.related.sift(hider(Some(&self.sieve)));
            self.list.reset(self.rows() + 2);
        }
        cx.notify();
    }

    pub fn open(&mut self, video: &Rc<Video>, cx: &mut Context<Self>) {
        self.video = Some(video.clone());
        self.details = None;
        self.rated = None;
        self.subscribe_button = None;
        self.comment_count = None;
        self.keep_course(video);
        self.is_saved = false;
        self.follow_download(cx);
        self.dislikes = None;
        self.up_next = None;
        self.related.clear();
        self.filters = Filters::default();
        self.sections = Sections::default();
        self.info_cards = InfoCards::default();
        self.notes.clear();
        self.can_report = false;
        self.next = None;
        self.more = None;
        self.has_more_failed = false;
        self.list.reset(2);
        self.stand.forget();
        self.about_scroll.set_offset(Point::default());
        // Whoever chooses in the list of the playlist goes on reading there.
        if self.course.is_none() || self.panel.kind != PanelKind::Playlist {
            self.panel = Panel::default();
        }
        self.transcript.forget();
        self.forget_live(video.id.clone(), cx);
        self.load(cx);
        if !self.is_saved {
            self.load_votes(cx);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(video) = self.video.clone() else { return };
        let (id, playlist, comment) =
            (video.id.clone(), video.playlist.clone(), video.comment.as_deref().map(str::to_owned));
        self.has_failed = false;
        self.comments.update(cx, |comments, cx| comments.wait(video.id.clone(), cx));
        if video.is_download || (DownloadList::of(cx).read(cx).is_offline() && self.is_downloaded(cx)) {
            return self.load_saved(cx);
        }
        let youtube = self.backend.youtube.clone();
        let page = self.backend.run({
            let playlist = playlist.map(|playlist| playlist.as_ref().clone());
            async move {
                let list = playlist.as_ref().map(|playlist| playlist.id.as_str());
                let params = playlist.as_ref().and_then(|playlist| playlist.params.as_deref()).or(comment.as_deref());
                youtube.watch_with_chat(&id, list, params).await
            }
        });
        self.load = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match page {
                    Ok(page) => {
                        this.show(page.watch, cx);
                        this.open_chat(page.chat, cx);
                    }
                    Err(error) if is_unreachable(&error) && this.is_downloaded(cx) => this.load_saved(cx),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the page didn't load: {error:#}");
                        this.has_failed = true;
                        this.comments.update(cx, Comments::give_up);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn show(&mut self, mut page: Found, cx: &mut Context<Self>) {
        let Some(video) = self.video.clone() else { return };
        let is_saved = self.is_saved;
        if let Some(left_off) = cx.try_global::<LeftOff>().filter(|_| !is_saved) {
            left_off.learn(&video.id, page.is_music());
        }
        self.comments.update(cx, |comments, cx| match is_saved {
            // What was saved with a video says nothing about them.
            true => comments.give_up(cx),
            false => comments.open(video.id.clone(), page.comments.take(), page.comments_message.take(), cx),
        });
        self.sieve.renew(cx.global::<Tools>().tidy());
        self.filters = Filters::new(take(&mut page.related.chips));
        self.add(take(&mut page.related));
        self.sections = Sections::new(take(&mut page.sections), page.making.take());
        self.info_cards = take(&mut page.cards).into();
        self.notes = take(&mut page.info_panels).into_iter().map(Note::from).collect();
        self.can_report = page.on_website.report.is_some();
        let next = page.up_next.take().filter(|next| {
            let listed = Listed { title: &next.title, channel: next.channel.as_deref(), ..Listed::default() };
            let is_hidden = self.related.hidden().any(|video| *video.id == *next.video_id);
            !is_hidden && !self.sieve.hides_listed(&listed)
        });
        self.up_next = match next {
            Some(next) => {
                let seconds = next.seconds;
                Some((Rc::new(next.into()), seconds))
            }
            None => self.related.first().cloned().map(|video| (video, None)),
        };
        self.set_course(page.playlist.take(), take(&mut page.steps), cx);
        self.transcript.params = page.transcript.take();
        let details = Details::new(page);
        self.subscribe_button = match details.creators.as_slice() {
            [one] if !self.is_saved => {
                let (id, name, is_on) = (one.id.clone().into(), one.name.clone(), one.is_subscribed);
                let bell = details.bell.clone();
                let button = cx.new(|cx| SubscribeButton::new(id, name, is_on, bell, Shape::Compact, cx));
                let events = cx.subscribe(&button, |_, _, event: &PageEvent, cx| match event {
                    PageEvent::Say(text) => cx.emit(WatchEvent::Say(text.clone())),
                    PageEvent::Needs(deed) => cx.emit(WatchEvent::Needs(*deed)),
                    PageEvent::Menu(menu) => cx.emit(WatchEvent::Menu(menu.clone())),
                    _ => {}
                });
                Some((button, events))
            }
            _ => None,
        };
        self.details = Some(details);
        self.count_your_dislike();
        self.list.remeasure_items(0..1);
        cx.emit(WatchEvent::Loaded);
        if video.comment.is_some() {
            self.show_panel(PanelKind::Comments, cx);
        }
    }

    // Whether the person sees the number is up to them.
    pub fn load_votes(&mut self, cx: &mut Context<Self>) {
        self.dislikes = None;
        self.votes = None;
        cx.notify();
        let Some(id) = self.video.as_ref().map(|video| video.id.clone()) else { return };
        let Some(votes) = count_dislikes(&id, cx) else { return };
        self.votes = Some(cx.spawn(async move |this, cx| {
            let dislikes = votes.await;
            let _ = this.update(cx, |this, cx| {
                this.dislikes = dislikes;
                this.count_your_dislike();
                cx.notify();
            });
        }));
    }

    fn count_your_dislike(&mut self) {
        if let Some(details) = &self.details {
            let is_yours = details.like_status == LikeStatus::Disliked;
            self.dislikes = self.dislikes.take().map(|count| count.with_yours(is_yours));
        }
    }

    fn add(&mut self, related: Related) {
        let old = self.related.len();
        let before = self.related.count();
        let videos = related.cards.into_iter().filter_map(|card| {
            let video = match card {
                Card::Video(video) => video.into(),
                Card::Trailer(trailer) => trailer.video.into(),
                // It plays as a whole, from its first video on.
                Card::Playlist(playlist) => {
                    let whole = Some(Rc::new(InPlaylist::new(playlist.id.clone())));
                    Video { playlist: whole, ..first_of(playlist)? }
                }
                Card::Short(_) | Card::Channel(_) | Card::Game(_) | Card::Post(_) => return None,
            };
            Some(Rc::new(video))
        });
        self.related.extend(videos, hider(Some(&self.sieve)));
        self.arrange(old, old);
        // A page without videos that still points to another one would load forever.
        // Hidden ones would load page after page.
        self.next = related.next.filter(|_| self.related.count() > before);
    }

    // Lines of related videos.
    pub(super) fn rows(&self) -> usize {
        self.related.len().div_ceil(self.columns)
    }

    // There were `old` related videos, and the first `kept` of them are still there.
    pub(super) fn arrange(&self, old: usize, kept: usize) {
        let (before, same) = (old.div_ceil(self.columns), kept / self.columns);
        self.list.splice(1 + same..1 + before, self.rows() - same);
    }

    // The player says so before each time that this is drawn.
    pub fn stand_beside(&mut self, beside: Option<Beside>) {
        self.beside = beside;
    }

    fn follow_columns(&mut self, columns: usize) {
        if self.columns == columns {
            return;
        }
        let lines = |columns: usize| -> Vec<Range<usize>> {
            let count = self.related.len();
            (0..count.div_ceil(columns)).map(|line| line * columns..((line + 1) * columns).min(count)).collect()
        };
        self.stand.note(&self.list, &lines(self.columns), 1);
        self.list.reset(lines(columns).len() + 2);
        self.stand.find(&self.list, &lines(columns), 1);
        self.columns = columns;
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.more.is_some() || self.has_more_failed || hides(Part::Related, cx) {
            return;
        }
        let Some(token) = self.next.clone() else { return };
        let youtube = self.backend.youtube.clone();
        let page = self.backend.run(async move { youtube.more_related(&token).await });
        self.more = Some(cx.spawn(async move |this, cx| {
            let page: Result<Related> = page.await;
            let _ = this.update(cx, |this, cx| {
                this.more = None;
                match page {
                    Ok(page) => this.add(page),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Warn), "more related videos didn't load: {error:#}");
                        this.has_more_failed = true;
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn is_loading(&self) -> bool {
        self.load.is_some()
    }

    pub fn title(&self) -> Option<SharedString> {
        self.details.as_ref().map(|details| details.title.clone()).filter(|title| !title.is_empty())
    }

    pub fn is_seen_through(&self) -> bool {
        self.is_seen_through
    }

    pub fn show_through(&mut self, is_seen_through: bool, cx: &mut Context<Self>) {
        if self.is_seen_through != is_seen_through {
            self.is_seen_through = is_seen_through;
            cx.notify();
        }
    }

    pub fn show_repeated(&mut self, start: Option<f64>, cx: &mut Context<Self>) {
        if self.repeated != start {
            self.repeated = start;
            cx.notify();
        }
    }

    // Who made the video, with their name.
    pub fn channel(&self) -> Option<(&str, &SharedString)> {
        let creator = self.details.as_ref()?.creators.first()?;
        Some((&creator.id, &creator.name))
    }

    // Whether the page says that everyone can see this video.
    pub fn is_public(&self, video_id: &str) -> bool {
        self.video.as_ref().is_some_and(|video| *video.id == *video_id)
            && self.details.as_ref().is_some_and(|details| details.is_public)
    }

    // Neither private nor unlisted. Nothing until the page is there.
    pub fn audience_is_public(&self) -> Option<bool> {
        self.details.as_ref().map(|details| details.is_public)
    }

    pub fn description(&self) -> &str {
        self.details.as_ref().map_or("", |details| &details.description.text)
    }

    // Written like 2026-03-05.
    pub fn published(&self) -> Option<Arc<str>> {
        self.details.as_ref()?.published.clone()
    }

    pub fn chapters(&self) -> &[Chapter] {
        self.details.as_ref().map_or(&[], |details| &details.chapters)
    }

    pub fn replays(&self) -> Option<&Rc<Replays>> {
        self.details.as_ref()?.replays.as_ref()
    }

    // With the seconds that YouTube wants to wait before it.
    pub fn up_next(&self) -> Option<(Rc<Video>, Option<u32>)> {
        let in_playlist = self.course.as_ref().and_then(|course| course.next.clone());
        in_playlist.map(|video| (video, None)).or_else(|| self.up_next.clone())
    }

    fn follow(&mut self, target: &Target, cx: &mut Context<Self>) {
        self.go_to(Destination::of(target), cx);
    }

    fn go_to(&mut self, to: Destination, cx: &mut Context<Self>) {
        match to.video() {
            Ok((video, start)) => {
                self.close_panel(cx);
                if self.video.as_ref().is_some_and(|open| open.id == video.id && video.playlist.is_none()) {
                    cx.emit(WatchEvent::Seek(start));
                } else {
                    cx.emit(WatchEvent::Open { video, start });
                }
            }
            Err(page) => {
                if !matches!(page, Destination::Outside(_) | Destination::Clip(_)) {
                    self.close_panel(cx);
                }
                cx.emit(WatchEvent::Go(page));
            }
        }
    }

    pub(super) fn open_channel(&mut self, id: &str, cx: &mut Context<Self>) {
        self.close_panel(cx);
        cx.emit(WatchEvent::Go(Destination::channel(id)));
    }

    // For when a related video goes, or comes back.
    pub(super) fn follows_wishes(cx: &Context<Self>) -> OnChange {
        let this = cx.weak_entity();
        Rc::new(move |cx| {
            let _ = this.update(cx, |this, cx| {
                this.skip_unwanted();
                this.list.remeasure_items(1..this.related.len() + 1);
                cx.notify();
            });
        })
    }

    // What nobody wants to see doesn't play next either.
    fn skip_unwanted(&mut self) {
        let is_gone = |video: &Rc<Video>| video.unwanted.as_ref().is_some_and(|unwanted| unwanted.is_gone());
        let Some((next, _)) = &self.up_next else { return };
        if self.related.iter().any(|video| video.id == next.id && is_gone(video)) {
            let other = self.related.iter().find(|video| !is_gone(video) && video.id != next.id);
            self.up_next = other.cloned().map(|video| (video, None));
        }
    }

    fn render_line(&self, index: usize, grid: Grid, width: f32, height: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = index.checked_sub(1) else {
            let filters = self.render_filters(cx.global::<Theme>(), cx);
            if self.beside.is_some() {
                return div().w_full().pt_1().children(filters).into_any_element();
            }
            return div().w_full().pt(self.room).child(self.render_details(cx)).children(filters).into_any_element();
        };
        if hides(Part::Related, cx) {
            return if line == 0 { div().w_full().pb(px(LAST_SPACE)) } else { div() }.into_any_element();
        }

        let first = line * self.columns;
        if first >= self.related.len() {
            return div()
                .w_full()
                .min_h(self.space_below(grid, width, height))
                .child(self.render_end(grid, width, cx))
                .into_any_element();
        }
        if !grid.is_large() {
            return self.render_related(first, (width, 0.0), cx);
        }
        let cell = grid.cell(width);
        let videos = (first..(first + self.columns).min(self.related.len()))
            .map(|place| div().flex_none().w(px(cell)).child(self.render_related(place, (cell, grid.radius), cx)));
        grid.line().children(videos.collect::<Vec<_>>()).into_any_element()
    }

    fn render_related(&self, place: usize, shape: (f32, f32), cx: &Context<Self>) -> AnyElement {
        let Some(video) = self.related.get(place) else { return div().into_any_element() };
        if let Some(card) = gone_card(place, video, || Self::follows_wishes(cx), cx.global()) {
            return card.into_any_element();
        }
        let (opener, asker) = (cx.weak_entity(), cx.weak_entity());
        let channel = video.channel_id.clone().map(|id| {
            let goer = cx.weak_entity();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = goer.update(cx, |this, cx| this.open_channel(&id, cx));
            }
        });
        let open = move |video: &Rc<Video>, _: &mut Window, cx: &mut App| {
            let _ = opener.update(cx, |_, cx| cx.emit(WatchEvent::Open { video: video.clone(), start: 0.0 }));
        };
        let ask = move |video: &Rc<Video>, _: &mut Window, cx: &mut App| {
            let video = video.clone();
            let _ = asker.update(cx, |this, cx| this.offer(&video, cx));
        };
        if self.beside.is_some() {
            return narrow_row(place, video, cx.global(), open, Some(ask), cx).into_any_element();
        }
        video_row(place, video, shape, open, ask, channel, cx).into_any_element()
    }

    fn render_end(&self, grid: Grid, width: f32, cx: &Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>();
        let end = div().w_full().pb(px(LAST_SPACE));
        let trouble = |text: &'static str| {
            div().w_full().p_6().flex().flex_col().items_center().gap_4().text_size(px(14.0)).child(text).child(
                div()
                    .id("try-again")
                    .role(Role::Button)
                    .aria_label(text::common::TRY_AGAIN.get())
                    .tall(36.0)
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(theme.chip)
                    .font_weight(FontWeight::MEDIUM)
                    .lights_up(theme)
                    .on_click(cx.listener(|this, _, _, cx| this.try_again(cx)))
                    .child(text::common::TRY_AGAIN.get()),
            )
        };
        if self.has_failed {
            end.child(trouble(text::watch::NO_DETAILS.get())).into_any_element()
        } else if self.has_more_failed {
            end.child(trouble(text::watch::MORE_NOT_LOADED.get())).into_any_element()
        } else if self.details.is_none() || self.next.is_some() {
            // After choosing a filter, there's nothing else on the page yet.
            let rows = if self.details.is_some() && self.related.is_empty() { 2 } else { 1 };
            if self.beside.is_some() {
                return end.children((0..4 * rows).map(|_| waiting_small_row(theme))).into_any_element();
            }
            let cell = grid.cell(width);
            let line = |_| {
                let all = (0..grid.columns).map(|_| div().flex_none().w(px(cell)).child(waiting_row(cell, theme)));
                grid.line().children(all)
            };
            end.children((0..rows).map(line)).into_any_element()
        } else if self.related.is_empty() && !self.filters.is_first() {
            let nothing = div().w_full().p_6().text_center().text_size(px(14.0)).text_color(theme.text_secondary);
            end.child(nothing.child(text::watch::NO_VIDEOS.get())).into_any_element()
        } else {
            end.into_any_element()
        }
    }

    fn try_again(&mut self, cx: &mut Context<Self>) {
        if self.has_failed {
            self.load(cx);
        } else {
            self.has_more_failed = false;
            self.load_more(cx);
        }
        cx.notify();
    }
}

impl Watch {
    fn render_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let safe = window.insets().safe_area;
        let space = window.viewport_size();
        let free = space.width - safe.left - safe.right;
        let width = f32::from(self.beside.map_or(free, |beside| beside.panel));
        let grid = match self.beside {
            None if is_large(window) => Grid::cards(width, true),
            _ => Grid::default(),
        };
        self.follow_columns(grid.columns);
        let background = cx.global::<Theme>().background;
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .when(!self.is_seen_through, |page| page.bg(background))
            .child(
                list(
                    self.list.clone(),
                    cx.processor(move |this, index: usize, _, cx| {
                        this.render_line(index, grid, width, space.height, cx)
                    }),
                )
                .size_full()
                .pb(safe.bottom),
            )
            .into_any_element()
    }
}

impl Watch {
    // Below the video, while the others are beside it.
    fn render_about_video(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let background = cx.global::<Theme>().background;
        div()
            .id("about-video")
            .size_full()
            .when(!self.is_seen_through, |page| page.bg(background))
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.about_scroll)
            .pb(window.insets().safe_area.bottom)
            .child(self.render_details(cx))
            .into_any_element()
    }
}

impl Render for Watch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_panel(cx);
        if let Some(Beside { video, height, panel }) = self.beside {
            let about = div().absolute().left_0().top(height).bottom_0().w(video).child(filled(&self.about_part));
            let others = div().absolute().left(video).top_0().bottom_0().w(panel).overflow_hidden();
            let others =
                others.child(unread(filled(&self.page_part), self.has_panel())).children(self.render_panel(window, cx));
            return div().relative().size_full().overflow_hidden().child(about).child(others);
        }
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(self.under_panel(filled(&self.page_part)))
            .children(self.keep_scrolling())
            .children(self.render_panel(window, cx))
    }
}
