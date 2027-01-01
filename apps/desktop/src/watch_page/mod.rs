mod context;
mod details;
mod dislikes;
mod extension_cards;
mod find;
mod full_screen;
mod info_panels;
mod live_chat;
mod live_facts;
mod on_screen;
mod on_website;
mod playlist_panel;
mod queue_panel;
mod related;
mod save_menu;
mod saved;
mod saved_comments;
mod sections;
mod shade;
mod shop;
mod side_panel;
mod up_next;
mod words;

use std::cell::Cell;
use std::collections::HashMap;
use std::mem::{replace, take};
use std::rc::Rc;

use ferristube_backend::DislikeCount;
use ferristube_innertube::{Related, Step, Target, UpNext, Watch, comment_params};
use ferristube_streamer::Cover;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, Entity, EventEmitter, Global, Pixels, ScrollEvent, ScrollHandle,
    SharedString, StyleRefinement, Subscription, Task, Window, WindowHandle, canvas, div, point, px,
};
use log::Level;

use self::context::ContextPanel;
pub use self::details::rating;
use self::details::{Details, placeholder as details_placeholder};
use self::extension_cards::ExtensionCards;
use self::find::CONTEXT;
use self::full_screen::{FullScreen, Offer, Panel};
use self::live_chat::{ChatPanel, ChatPanelEvent, ChatWindow};
use self::live_facts::LiveFactsClock;
use self::playlist_panel::{PlaylistView, Repeat};
use self::queue_panel::QueuePanel;
pub use self::queue_panel::{Beside, Room};
use self::related::{CHIPS, RelatedView, THUMBNAIL, placeholder as related_placeholder};
pub use self::save_menu::SaveMenu;
use self::saved::Origin;
use self::saved_comments::SavedComments;
pub use self::shade::Shade;
use self::side_panel::{SideEvent, SidePanel};
use self::up_next::UpNextView;
use crate::autoscroll::Scroller;
use crate::backend::{Backend, unless_offline};
use crate::browser::open_in_browser;
use crate::card_state::Clicks;
use crate::cards::VideoCard;
use crate::comments_view::{CommentsEvent, CommentsView};
use crate::context_menu::Action;
use crate::discord::{Shareable, Source, show as show_on_discord};
use crate::downloads::DownloadList;
use crate::exact_dates::ExactDates;
use crate::extensions::Extensions;
use crate::find::drawn;
use crate::info_cards::InfoCards;
use crate::left_off::left_off;
use crate::library::Subscriptions;
use crate::navigation::{PageEvent, Place};
use crate::notifications_panel::OpenComment;
use crate::overlay::show as show_in_overlay;
use crate::player::{OpenCards, OpenExtensionCards, PlayerView, Subscribe, is_theater};
use crate::queue::{Facts, Queue, Queued};
use crate::rich_text::follow;
use crate::scrollbar::page_scrollbar;
use crate::settings::Settings;
use crate::streamer::{covers, is_title_covered, small_cover};
use crate::subscribe_button::{SubscribeButton, SubscribeEvent};
use crate::theme::Theme;
use crate::user_extensions::UserExtensions;

pub const TOP_BAR: f32 = 56.0;
const MARGIN: f32 = 15.0;
const TOP: f32 = 11.0;
const RELATED_WIDTH: f32 = 393.0;
const TWO_COLUMNS_FROM: f32 = 1000.0;
// Room the website keeps under the player for the title.
const BELOW_PLAYER: f32 = 136.0;
const ASPECT: f32 = 16.0 / 9.0;
const MIN_PLAYER_WIDTH: f32 = 640.0;
const PLAYER_RADIUS: f32 = 12.0;
const MIN_PANEL: f32 = 360.0;
const GAP: f32 = 16.0;
const PANEL_GAP: f32 = 12.0;
// How much of the window a panel next to the player can have.
const MAX_BESIDE: f32 = 0.5;

// Set right before a playlist opens to start it with shuffle on.
pub struct StartShuffled(pub Step);

// To a playlist that other videos interrupt.
struct WayBack {
    step: Step,
    repeat: Repeat,
    is_shuffled: bool,
}

impl Global for StartShuffled {}

pub struct WatchPage {
    backend: Backend,
    player: Entity<PlayerView>,
    comments: Entity<CommentsView>,
    related: Entity<RelatedView>,
    playlist: Entity<PlaylistView>,
    queue: Entity<Queue>,
    queue_panel: Entity<QueuePanel>,
    queue_height: f32,
    // Where the column with the queue was in the last frame.
    secondary: Rc<Cell<Option<Bounds<Pixels>>>>,
    side: Entity<SidePanel>,
    extension_cards: Entity<ExtensionCards>,
    cards: Rc<InfoCards>,
    // Someone came for a comment, which YouTube sends as the first one.
    is_comment_wanted: bool,
    // They opened below the player, and the page has to go there.
    is_side_wanted: bool,
    chat: Entity<ChatPanel>,
    // The chats that have a window of their own.
    chat_windows: Vec<(String, WindowHandle<ChatWindow>)>,
    live_facts: LiveFactsClock,
    save: Entity<SaveMenu>,
    up_next: Entity<UpNextView>,
    way_back: Option<WayBack>,
    context: Entity<ContextPanel>,
    subscribe: Entity<SubscribeButton>,
    video_id: SharedString,
    playlist_id: Option<String>,
    origin: Origin,
    // What the button for it says.
    download: SharedString,
    details: Option<Details>,
    // Of a download.
    saved_comments: Option<SavedComments>,
    shareable: Option<Shareable>,
    // What the person wants to see though Streamer mode covers it.
    uncovered: Uncovered,
    // The name and ID of the channel.
    owner: Option<(SharedString, SharedString)>,
    steps: Vec<Step>,
    suggested: Option<UpNext>,
    dislikes: Option<DislikeCount>,
    votes: Option<Task<()>>,
    is_description_open: bool,
    full_screen: FullScreen,
    load: Option<Task<()>>,
    comment_load: Option<Task<()>>,
    has_failed: bool,
    // While the player is on its way, it's drawn above the page, and this is where it goes.
    pub is_player_away: bool,
    pub slot: Rc<Cell<Option<Bounds<Pixels>>>>,
    // Where the player was in the last frame of the page.
    pub player_place: Rc<Cell<Option<Bounds<Pixels>>>>,
    scroll: ScrollHandle,
    // Of the cards at the end of the video.
    other_channels: HashMap<SharedString, Clicks<bool>>,
    _subscriptions: [Subscription; 24],
}

#[derive(Clone, Copy, Default)]
struct Uncovered {
    title: bool,
    related: bool,
}

impl EventEmitter<PageEvent> for WatchPage {}

impl WatchPage {
    pub fn new(player: Entity<PlayerView>, queue: Entity<Queue>, cx: &mut Context<Self>) -> Self {
        let comments = cx.new(CommentsView::new);
        let related = cx.new(RelatedView::new);
        let playlist = cx.new(PlaylistView::new);
        let focus = player.read(cx).focus.clone();
        let queue_panel = cx.new(|cx| QueuePanel::new(queue.clone(), focus, cx));
        let side = cx.new(SidePanel::new);
        let extension_cards = cx.new(ExtensionCards::new);
        let chat = cx.new(|cx| ChatPanel::new(player.clone(), cx));
        let save = cx.new(SaveMenu::new);
        let up_next = cx.new(UpNextView::new);
        let context = cx.new(ContextPanel::new);
        let subscribe = cx.new(SubscribeButton::new);
        let subscriptions = [
            cx.subscribe(&subscribe, |this, _, event, cx| match event {
                SubscribeEvent::Page(event) => cx.emit(event.clone()),
                SubscribeEvent::Changed { channel, is_subscribed } => {
                    this.show_subscription(channel, *is_subscribed, cx);
                }
            }),
            cx.subscribe(&comments, |this, _, event, cx| match event {
                CommentsEvent::Open(target) => this.follow(target, cx),
                CommentsEvent::Notice(text) => cx.emit(PageEvent::Notice(text.clone())),
                CommentsEvent::Menu(menu) => cx.emit(PageEvent::Menu(menu.clone())),
                CommentsEvent::SignIn => cx.emit(PageEvent::SignIn),
                CommentsEvent::Reveal(top) => {
                    let offset = this.scroll.offset();
                    this.scroll.set_offset(point(offset.x, offset.y - *top + px(TOP_BAR + GAP)));
                    cx.notify();
                }
            }),
            cx.subscribe(&side, |this, _, event: &SideEvent, cx| match event {
                SideEvent::Seek(start) => this.jump_to(*start, cx),
                SideEvent::Repeat(start) => {
                    this.player.update(cx, |player, cx| player.toggle_chapter_repeat(*start, cx));
                }
            }),
            cx.subscribe(&side, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&player, |this, _, event: &OpenCards, cx| this.toggle_cards(event, cx)),
            cx.subscribe(&player, |this, _, _: &OpenExtensionCards, cx| this.toggle_panel(Panel::Extensions, cx)),
            cx.subscribe(&extension_cards, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            // The page makes room for the first card, and takes it back after the last.
            cx.observe(&UserExtensions::of(cx), |_, _, cx| cx.notify()),
            cx.subscribe(&chat, |this, _, event, cx| match event {
                ChatPanelEvent::Open(target) => this.follow(target, cx),
                ChatPanelEvent::SignIn => cx.emit(PageEvent::SignIn),
                ChatPanelEvent::Notice(text) => cx.emit(PageEvent::Notice(text.clone())),
                ChatPanelEvent::Report(form) => cx.emit(PageEvent::Act(Action::Report(form.clone()))),
                ChatPanelEvent::PopOut => this.pop_out_chat(cx),
            }),
            cx.subscribe(&related, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.observe(&playlist, |this, _, cx| this.update_previous(cx)),
            cx.observe(&queue, |this, _, cx| this.update_previous(cx)),
            cx.subscribe(&queue_panel, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&playlist, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&save, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&up_next, |this, up_next, event: &PageEvent, cx| {
                // Otherwise the person has picked this very video.
                if let PageEvent::Go(place) = event
                    && up_next.read(cx).has_run_out()
                {
                    this.player.update(cx, |player, _| player.expect(place, false));
                }
                cx.emit(event.clone());
            }),
            cx.subscribe(&context, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&player, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&player, |this, _, event: &Subscribe, cx| {
                this.subscribe_to(event.channel.clone(), event.is_wanted, cx);
            }),
            cx.observe_global::<Extensions>(|this, cx| {
                this.load_votes(cx);
                this.tell_others(cx);
            }),
            cx.observe(&player, |this, player, cx| {
                this.tell_others(cx);
                let repeated = player.read(cx).repeated_chapter();
                this.side.update(cx, |side, cx| side.show_repeated(repeated, cx));
            }),
            Subscriptions::follow(cx, Self::on_subscribed),
            Extensions::redraw_with_brandings(cx),
            cx.observe(&DownloadList::of(cx), |this, list, cx| {
                let label = list.read(cx).label(&this.video_id).1;
                if this.download != label {
                    this.download = label;
                    cx.notify();
                }
            }),
        ];
        Self {
            backend: cx.global::<Backend>().clone(),
            player,
            comments,
            related,
            playlist,
            queue,
            queue_panel,
            queue_height: 0.0,
            secondary: Rc::default(),
            side,
            extension_cards,
            cards: Rc::default(),
            is_comment_wanted: false,
            is_side_wanted: false,
            chat,
            chat_windows: Vec::new(),
            live_facts: LiveFactsClock::default(),
            save,
            up_next,
            way_back: None,
            context,
            subscribe,
            video_id: SharedString::default(),
            playlist_id: None,
            origin: Origin::YouTube,
            download: SharedString::default(),
            details: None,
            saved_comments: None,
            shareable: None,
            uncovered: Uncovered::default(),
            owner: None,
            steps: Vec::new(),
            suggested: None,
            dislikes: None,
            votes: None,
            is_description_open: false,
            full_screen: FullScreen::default(),
            load: None,
            comment_load: None,
            has_failed: false,
            is_player_away: false,
            slot: Rc::default(),
            player_place: Rc::default(),
            scroll: ScrollHandle::new(),
            other_channels: HashMap::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn open(&mut self, video_id: String, playlist: Option<String>, cx: &mut Context<Self>) {
        let is_it = |step: &&Step| step.playlist.is_some() && step.playlist == playlist && step.video_id == video_id;
        let shuffled = cx.has_global::<StartShuffled>().then(|| cx.remove_global::<StartShuffled>().0);
        let shuffled = shuffled.filter(|step| is_it(&step));
        let way_back = self.way_back.take_if(|way| is_it(&&way.step));
        self.keep_way_back(playlist.as_ref(), cx);
        let step = shuffled.as_ref().or_else(|| way_back.as_ref().map(|way| &way.step));
        let step = step.or_else(|| self.steps.iter().find(is_it));
        let comment = cx.has_global::<OpenComment>().then(|| cx.remove_global::<OpenComment>());
        let comment = comment.filter(|comment| comment.video_id == video_id).map(|comment| comment.params);
        self.is_comment_wanted = comment.is_some();
        let params = comment.or_else(|| step.and_then(|step| step.params.clone()));
        self.clear(video_id.clone(), playlist.clone(), cx);
        if let Some(WayBack { repeat, is_shuffled, .. }) = way_back {
            self.playlist.update(cx, |panel, _| panel.set_order(repeat, is_shuffled));
        }
        if shuffled.is_some() {
            self.playlist.update(cx, |panel, _| panel.shuffle());
        }
        self.load_votes(cx);
        let youtube = self.backend.youtube.clone();
        let load = self
            .backend
            .run(async move { youtube.watch_with_chat(&video_id, playlist.as_deref(), params.as_deref()).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let watch = load.await;
            let _ = this.update(cx, |this, cx| match watch {
                Ok(page) => {
                    let channel_id = Some(page.watch.channel.id.clone().into());
                    let video_id = this.video_id.clone();
                    this.show(page.watch, cx);
                    this.chat.update(cx, |chat, cx| {
                        chat.open(&video_id, channel_id, page.chat, page.is_chat_open, cx);
                    });
                }
                Err(error) => {
                    log::log!(unless_offline(&error, Level::Error), "the page didn't load: {error:#}");
                    this.has_failed = true;
                    cx.notify();
                    if DownloadList::of(cx).read(cx).is_downloaded(&this.video_id) {
                        this.load_saved(cx);
                    } else {
                        cx.emit(PageEvent::Notice("The details for this video didn't load.".into()));
                    }
                }
            });
        }));
        cx.notify();
    }

    fn clear(&mut self, video_id: String, playlist: Option<String>, cx: &mut Context<Self>) {
        if self.video_id != video_id {
            self.scroll.set_offset(point(px(0.0), px(0.0)));
        }
        self.video_id = video_id.clone().into();
        self.playlist_id.clone_from(&playlist);
        self.origin = Origin::YouTube;
        self.download = DownloadList::of(cx).read(cx).label(&self.video_id).1;
        self.details = None;
        self.comment_load = None;
        self.has_failed = false;
        self.saved_comments = None;
        self.shareable = None;
        self.cover_again(cx);
        self.steps.clear();
        self.other_channels.clear();
        self.suggested = None;
        self.is_description_open = false;
        self.uncover();
        self.comments.update(cx, |comments, cx| comments.open(None, cx));
        self.related.update(cx, |related, cx| related.set(Related::default(), cx));
        self.playlist.update(cx, |panel, cx| panel.go_to(playlist.as_deref(), &video_id, cx));
        self.side.update(cx, SidePanel::close);
        self.chat.update(cx, ChatPanel::close);
        self.live_facts.reset();
        self.save.update(cx, SaveMenu::close);
        self.up_next.update(cx, UpNextView::close);
        self.context.update(cx, ContextPanel::clear);
        self.dislikes = None;
        self.votes = None;
    }

    fn load_votes(&mut self, cx: &mut Context<Self>) {
        if self.video_id.is_empty() || self.origin == Origin::Download {
            return;
        }
        let extras = cx.global::<Extensions>().video(&self.video_id, None, cx);
        self.votes = Some(cx.spawn(async move |this, cx| {
            let votes = extras.await.dislikes;
            let _ = this.update(cx, |this, cx| {
                let is_disliked = this.is_disliked();
                this.dislikes = votes.map(|votes| DislikeCount::new(votes.dislikes, is_disliked));
                cx.notify();
            });
        }));
    }

    fn show(&mut self, mut watch: Watch, cx: &mut Context<Self>) {
        let video_id = self.video_id.clone();
        // They only load once they're on screen, which they never are while they're hidden.
        self.comments.update(cx, |comments, cx| {
            comments.open(watch.comments.take(), cx);
            comments.explain(watch.comments_message.take());
            if take(&mut self.is_comment_wanted) {
                comments.reveal_first(cx);
            }
        });
        self.related.update(cx, |related, cx| related.set(take(&mut watch.related), cx));
        self.playlist.update(cx, |panel, cx| panel.set(watch.playlist.take(), &video_id, cx));
        self.steps = take(&mut watch.steps);
        self.suggested = watch.up_next.take();
        self.cards = Rc::new(take(&mut watch.cards).into());
        self.player.update(cx, |player, cx| {
            player.set_facts(&mut watch, cx);
            player.set_cards(self.cards.clone(), cx);
        });
        // It asks YouTube and others about the channel, which nobody may hear of for a download.
        if self.origin == Origin::YouTube {
            left_off(cx).learn(&video_id, watch.is_music());
            self.context.update(cx, |context, cx| context.set(&watch, cx));
        }
        self.owner = Some((watch.channel.name.clone().into(), watch.channel.id.clone().into()));
        self.shareable = Shareable::of(&video_id, &watch).filter(|_| self.origin == Origin::YouTube);
        let bell = take(&mut watch.channel.bell);
        self.subscribe.update(cx, |button, cx| {
            let channel = &watch.channel;
            button.set(channel.id.clone().into(), channel.name.clone().into(), channel.is_subscribed, bell, cx);
        });
        if let Some(date) = watch.exact_date.as_ref().filter(|_| watch.published.is_some()) {
            ExactDates::learn(&video_id, date, cx);
        }
        self.details = Some(Details::new(&video_id, watch, self.cards.clone(), cx));
        self.count_your_dislike();
        cx.notify();
    }

    // Discord, and OBS.
    fn tell_others(&self, cx: &mut Context<Self>) {
        let player = self.player.read(cx);
        let playing = self.shareable.as_ref().zip(player.moment(&self.video_id));
        let now = self.shareable.as_ref().zip(player.moment_or_pause(&self.video_id));
        show_on_discord(Source::Video, playing, cx);
        let now = now.map(|(video, (moment, is_paused))| (video, moment, is_paused));
        show_in_overlay(Source::Video, now, cx);
    }

    pub fn is_waiting(&self) -> bool {
        self.details.is_none() && self.origin == Origin::YouTube && !self.has_failed
    }

    pub fn scroller(&self) -> Scroller {
        Scroller::Page(self.scroll.clone())
    }

    pub fn title(&self, cx: &App) -> Option<SharedString> {
        let title = self.details.as_ref().map(|details| self.shown_title(details, cx));
        if self.is_title_covered(cx) { Some("Video".into()) } else { title }
    }

    // For when the page isn't on screen any more.
    pub fn cover_again(&mut self, cx: &mut Context<Self>) {
        self.uncovered = Uncovered::default();
        self.playlist.update(cx, |panel, _| panel.is_uncovered = false);
    }

    pub fn video_id(&self) -> &str {
        &self.video_id
    }

    // Whether the page says that everyone can see this video.
    pub fn is_public(&self, video_id: &str) -> bool {
        self.shareable.as_ref().is_some_and(|video| video.video_id == video_id)
    }

    // Nothing says whether a download is of a public video.
    pub(super) fn is_title_covered(&self, cx: &App) -> bool {
        !self.uncovered.title && self.details.is_some() && is_title_covered(self.shareable.is_some(), cx)
    }

    pub(super) fn uncover_title(&mut self, cx: &mut Context<Self>) {
        self.uncovered.title = true;
        cx.notify();
    }

    fn is_related_covered(&self, cx: &App) -> bool {
        covers(Cover::Related, cx) && !self.uncovered.related
    }

    fn render_covered_related(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let text = "Streamer mode is on, so the related videos are covered.";
        let on_show = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.uncovered.related = true;
            cx.notify();
        });
        div().w_full().rounded(px(PLAYER_RADIUS)).border_1().border_color(theme.outline).child(small_cover(
            "show-related",
            text,
            theme,
            on_show,
        ))
    }

    fn update_previous(&mut self, cx: &mut Context<Self>) {
        let has_previous = self.previous_place(cx).is_some();
        self.player.update(cx, |player, cx| {
            if player.has_previous != has_previous {
                player.has_previous = has_previous;
                cx.notify();
            }
        });
        cx.notify();
    }

    // The video of the page, for the queue.
    pub fn playing(&self, cx: &App) -> Queued {
        let facts = self.details.as_ref().map(|details| {
            let (channel, channel_id) = self.owner.clone().unzip();
            Rc::new(Facts {
                title: details.title.clone(),
                channel,
                channel_id,
                length: self.player.read(cx).length(),
                is_live: false,
                thumbnail: Some(format!("https://i.ytimg.com/vi/{}/mqdefault.jpg", self.video_id).into()),
                is_public: self.shareable.is_some(),
            })
        });
        Queued { video_id: self.video_id.clone(), facts }
    }

    pub fn queue_panel(&self) -> &Entity<QueuePanel> {
        &self.queue_panel
    }

    pub fn is_counting_down(&self, cx: &App) -> bool {
        self.up_next.read(cx).is_open()
    }

    // What the player's Next button opens.
    pub fn next_place(&self, cx: &App) -> Option<Place> {
        self.queue.read(cx).next_place().or_else(|| self.next_on_page(cx))
    }

    // What follows although nobody presses anything.
    pub fn next_by_itself(&self, cx: &App) -> Option<Place> {
        let suggested = || self.suggested(cx).filter(|_| cx.global::<Settings>().autoplay);
        let place = self.queue.read(cx).next_place().or_else(|| self.next_in_playlist(cx));
        place.or_else(|| suggested().map(|video| Place::video(video.video_id)))
    }

    // Where the playlist goes on that this video plays in.
    pub fn next_in_playlist(&self, cx: &App) -> Option<Place> {
        self.next_on_page(cx).filter(|place| matches!(place, Place::Video { playlist: Some(_), .. }))
    }

    fn next_on_page(&self, cx: &App) -> Option<Place> {
        let playlist = self.playlist.read(cx);
        if let Some(step) = self.step(cx).filter(|step| !self.is_hidden(step, cx)) {
            let (video_id, playlist) = (step.video_id.clone(), step.playlist.clone());
            return Some(Place::Video { video_id, start: 0.0, playlist, comment: None });
        }
        let first = || Some(self.related.read(cx).first_video()?.video_id.to_string());
        let suggested = || self.suggested(cx).map(|video| video.video_id).or_else(first).map(Place::video);
        playlist.following().or_else(suggested)
    }

    fn step(&self, cx: &App) -> Option<&Step> {
        let playlist = self.playlist.read(cx);
        let is_looped = playlist.repeat() != Repeat::Off;
        self.steps.iter().find(|step| step.is_looped == is_looped && step.is_shuffled == playlist.is_shuffled())
    }

    // How the playlist goes on once the videos have played that come in between.
    fn keep_way_back(&mut self, playlist: Option<&String>, cx: &App) {
        if !self.queue.read(cx).will_resume() {
            self.way_back = None;
        } else if let Some(step) =
            self.step(cx).filter(|step| step.playlist.is_some() && step.playlist.as_ref() != playlist)
        {
            let order = self.playlist.read(cx);
            self.way_back =
                Some(WayBack { step: step.clone(), repeat: order.repeat(), is_shuffled: order.is_shuffled() });
        }
    }

    // A playlist goes on whatever is in it.
    fn is_hidden(&self, step: &Step, cx: &App) -> bool {
        let related = self.related.read(cx);
        let is_suggested = |video: &&UpNext| video.video_id == step.video_id;
        step.playlist.is_none()
            && (related.has_hidden(&step.video_id)
                || self.suggested.as_ref().filter(is_suggested).is_some_and(|video| related.hides(video)))
    }

    // What YouTube wants to play next, or the first related video if the user hides that one.
    fn suggested(&self, cx: &App) -> Option<UpNext> {
        let related = self.related.read(cx);
        let suggested = self.suggested.as_ref()?;
        if related.hides(suggested) {
            return related.first_video().map(VideoCard::up_next);
        }
        Some(suggested.clone())
    }

    pub fn previous_place(&self, cx: &App) -> Option<Place> {
        let (playlist, queue) = (self.playlist.read(cx).previous(), self.queue.read(cx));
        // While something else plays, the queue only waits.
        let (first, second) = match queue.current() {
            Some(_) => (queue.previous_place(), playlist),
            None => (playlist, queue.previous_place()),
        };
        first.or(second)
    }

    // The queue and a playlist go on by themselves. Anything else is announced first, and only with autoplay on.
    pub fn on_ended(&mut self, cx: &mut Context<Self>) {
        if self.playlist.read(cx).repeat() == Repeat::Video {
            self.player.update(cx, PlayerView::replay);
            return;
        }
        if cx.global::<Settings>().playback.stops_at_end {
            return;
        }
        if let Some(next) = self.queue.read(cx).next_place().or_else(|| self.next_in_playlist(cx)) {
            self.player.update(cx, |player, _| player.expect(&next, false));
            cx.emit(PageEvent::Go(next));
        } else if cx.global::<Settings>().autoplay
            && let Some(video) = self.suggested(cx)
        {
            let length = self.related.read(cx).length_of(&video.video_id);
            self.up_next.update(cx, |up_next, cx| up_next.start(&video, length, cx));
            cx.notify();
        }
    }

    // For when the video plays again after it ended.
    pub fn cancel_up_next(&mut self, cx: &mut Context<Self>) {
        self.up_next.update(cx, UpNextView::close);
    }

    // The countdown, to draw over a player that isn't on this page.
    pub fn up_next_over(&mut self, height: f32, cx: &mut Context<Self>) -> Option<Entity<UpNextView>> {
        self.up_next.read(cx).is_open().then(|| {
            self.up_next.update(cx, |up_next, _| {
                up_next.player_height = height;
                up_next.radius = PLAYER_RADIUS;
            });
            self.up_next.clone()
        })
    }

    pub fn shade(&self, window: &Window, cx: &App) -> Shade {
        let ambient = self.player.read(cx).ambient(window, cx).filter(|ambient| ambient.text_shade > 0.0);
        Shade(ambient.map(|ambient| cx.global::<Theme>().background.opacity(ambient.text_shade).into()))
    }

    // The related videos, with a shade behind their text but not between their pictures.
    fn render_related(&self, shade: Shade, cx: &App) -> Div {
        let related = self.related.read(cx);
        let chips = if related.has_chips() { CHIPS } else { 0.0 };
        // The page redraws for the player's clock. A cached view is only rebuilt when it changes or scrolls.
        let style = StyleRefinement::default().w_full().h(related.height());
        let text = div().absolute().left(px(THUMBNAIL)).right_0().top(px(chips)).bottom_0();
        div()
            .relative()
            .when(shade.0.is_some(), |view| {
                let chips = div().absolute().top_0().left_0().right_0().h(px(chips));
                view.child(shade.soft(chips)).child(shade.soft(text))
            })
            .child(self.related.clone().cached(style))
    }

    // The queue grows above what the person is looking at, which has to stay where it is.
    fn hold_place(&mut self, height: f32, is_out_of_sight: bool) {
        let grown = height - replace(&mut self.queue_height, height);
        if grown != 0.0 && is_out_of_sight {
            let offset = self.scroll.offset();
            self.scroll.set_offset(point(offset.x, (offset.y - px(grown)).min(px(0.0))));
        }
    }

    fn toggle_cards(&mut self, event: &OpenCards, cx: &mut Context<Self>) {
        if self.toggle_cards_in_full_screen(event.is_by_keyboard, cx) {
            return;
        }
        if self.side.read(cx).has_cards() {
            self.side.update(cx, SidePanel::close);
            return;
        }
        let cards = self.cards.clone();
        self.side.update(cx, |side, cx| side.show_cards(cards, event.is_by_keyboard, cx));
        self.is_side_wanted = true;
        cx.notify();
    }

    fn pop_out_chat(&mut self, cx: &mut Context<Self>) {
        let video_id = self.chat.read(cx).video_id().to_owned();
        // Those that were closed can't be reached any more.
        self.chat_windows.retain(|(_, window)| window.update(cx, |_, _, _| ()).is_ok());
        if let Some((_, window)) = self.chat_windows.iter().find(|(shown, _)| *shown == video_id) {
            let _ = window.update(cx, |_, window, _| window.activate_window());
            return;
        }
        let Some(popped) = self.chat.update(cx, ChatPanel::popped) else { return };
        let events = cx.subscribe(&popped, |_, _, event, cx| match event {
            ChatPanelEvent::Open(target) => follow(target, cx),
            ChatPanelEvent::SignIn => cx.emit(PageEvent::SignIn),
            _ => {}
        });
        events.detach();
        let opened = ChatWindow::open(popped, cx);
        cx.spawn(async move |this, cx| {
            let opened = opened.await;
            let _ = this.update(cx, |this, cx| match opened {
                Ok(window) => this.chat_windows.push((video_id, window)),
                Err(error) => {
                    log::error!("the chat's window didn't open: {error:#}");
                    this.chat.update(cx, ChatPanel::show);
                    cx.emit(PageEvent::Notice("The chat's window didn't open. Try again.".into()));
                }
            });
        })
        .detach();
    }

    fn jump_to(&mut self, start: f64, cx: &mut Context<Self>) {
        self.cancel_up_next(cx);
        self.player.update(cx, |player, cx| player.seek(start, cx));
        self.scroll_to_top(cx);
    }

    // Of the video that is already here. `params` puts it on top of the others.
    fn show_comment(&mut self, params: String, cx: &mut Context<Self>) {
        let (youtube, video_id) = (self.backend.youtube.clone(), self.video_id.to_string());
        let page = self.backend.run(async move { youtube.watch_page(&video_id, None, Some(&params)).await });
        self.comment_load = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| match page {
                Ok(page) => this.comments.update(cx, |comments, cx| {
                    comments.open(page.comments, cx);
                    comments.explain(page.comments_message);
                    comments.reveal_first(cx);
                }),
                Err(error) => {
                    log::log!(unless_offline(&error, Level::Error), "the comment didn't load: {error:#}");
                    cx.emit(PageEvent::Notice("The comment didn't load. Try again.".into()));
                }
            });
        }));
    }

    fn scroll_to_top(&self, cx: &mut Context<Self>) {
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn follow(&mut self, target: &Target, cx: &mut Context<Self>) {
        match (Place::of(target), target) {
            (Some(Place::Video { video_id, start, playlist: None, comment }), _) if video_id == self.video_id => {
                match comment.as_deref().and_then(comment_params) {
                    Some(params) if start == 0.0 => self.show_comment(params, cx),
                    _ => self.jump_to(start, cx),
                }
            }
            (Some(place), _) => cx.emit(PageEvent::Go(place)),
            (None, Target::Web(url)) => open_in_browser(url, cx),
            (None, _) => {}
        }
    }
}

// Keeps the page still while a list inside it scrolls. `scrolled` and `max` are how far down the list is, and how far
// it goes.
fn hold_page(event: &ScrollEvent, scrolled: Pixels, max: Pixels, window: &Window, cx: &mut App) {
    let delta = event.delta.pixel_delta(window.line_height()).y;
    if (delta > px(0.0) && scrolled > px(0.0)) || (delta < px(0.0) && scrolled < max) {
        cx.stop_propagation();
    }
}

impl Render for WatchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
        self.follow_live_facts(window, cx);
        let is_theater = is_theater(cx);
        let is_side_wanted = take(&mut self.is_side_wanted);
        let is_side_open = self.side.read(cx).is_open();
        // A player as wide as the window leaves no room below it.
        let is_beside = is_theater && !window.is_fullscreen() && self.side.read(cx).is_about_cards();
        let width_beside = is_beside.then(|| RELATED_WIDTH.min(width * MAX_BESIDE));
        self.side.update(cx, |side, _| side.width_beside = width_beside);
        let extensions = cx.global::<Extensions>();
        let is_saved = self.origin != Origin::YouTube;
        let hides_related = is_saved || extensions.tidy().hides(Part::Related);
        let hides_saved_comments = extensions.tidy().hides(Part::Comments);
        let hides_comments = is_saved || hides_saved_comments;
        let hides_shop = is_saved || extensions.tidy().hides(Part::Shop);
        let has_chat = self.chat.read(cx).is_shown() && !extensions.tidy().hides(Part::LiveChat);
        let has_extensions = ExtensionCards::is_shown(cx);
        if window.is_fullscreen() {
            let has_comments = !hides_comments && !(has_chat && self.comments.read(cx).are_turned_off());
            let has_related = !hides_related && !self.is_related_covered(cx);
            let offer = Offer { has_related, has_comments, has_chat, has_extensions };
            return self.render_full_screen(offer, window, cx);
        }
        self.reset_full_screen(cx);
        let has_panel = has_chat
            || has_extensions
            || (is_side_open && !is_beside)
            || self.playlist.read(cx).is_open()
            || self.queue_panel.read(cx).is_shown();
        let has_two_columns = width >= TWO_COLUMNS_FROM && (has_panel || !hides_related);

        let sides = 2.0 * MARGIN + if has_two_columns { MARGIN + RELATED_WIDTH } else { 0.0 };
        let tallest = height - TOP_BAR - TOP - BELOW_PLAYER;
        let primary = (width - sides).min((tallest * ASPECT).max(MIN_PLAYER_WIDTH));
        let content = primary + sides - 2.0 * MARGIN;
        let theater_height = (width / ASPECT).min((height - TOP_BAR - BELOW_PLAYER).max(MIN_PLAYER_WIDTH / ASPECT));
        let player_height = if is_theater { theater_height } else { primary / ASPECT };

        let up_next = self.up_next.read(cx).is_open().then(|| self.up_next.clone());
        if up_next.is_some() {
            self.up_next.update(cx, |up_next, _| {
                up_next.player_height = player_height;
                up_next.radius = if is_theater { 0.0 } else { PLAYER_RADIUS };
            });
        }
        let place = self.player_place.clone();
        let player = div()
            .relative()
            .w_full()
            .h(px(player_height))
            .child(canvas(move |bounds, _, _| place.set(Some(bounds)), |_, (), _, _| ()).absolute().inset_0());
        // A busy chat redraws the page many times a second, and the controls don't change with it.
        let player = if self.is_player_away {
            let slot = self.slot.clone();
            player.child(canvas(move |bounds, _, _| slot.set(Some(bounds)), |_, (), _, _| ()).size_full())
        } else if has_chat {
            player.child(self.player.clone().cached(StyleRefinement::default().size_full()))
        } else {
            player.child(self.player.clone())
        };
        let player = player.children(up_next);
        let player = match is_beside {
            true => div().w_full().flex().child(player.flex_1().min_w_0()).child(self.side.clone()),
            false => player,
        };

        let panel_height = if has_two_columns { (primary / ASPECT).max(MIN_PANEL) } else { MIN_PANEL };
        self.playlist.update(cx, |playlist, _| {
            playlist.max_height = panel_height;
            playlist.is_in_full_screen = false;
        });
        let side_height = if is_beside { player_height } else { panel_height };
        self.side.update(cx, |side, _| side.height = side_height);
        if is_side_wanted {
            let below = TOP + player_height + PANEL_GAP + panel_height - (height - TOP_BAR);
            let hidden = if is_beside || has_two_columns { 0.0 } else { below.max(0.0) };
            self.scroll.set_offset(point(px(0.0), px(-hidden)));
        }
        self.related.update(cx, |related, _| {
            related.grid = None;
            related.is_endless = has_two_columns;
            related.width = if has_two_columns { RELATED_WIDTH } else { primary };
        });
        let is_queue_above = self.secondary.get().is_some_and(|column| {
            let mouse = window.mouse_position().x;
            let is_beside = if window.is_rtl() { mouse <= column.right() } else { mouse >= column.left() };
            let is_in_column = !has_two_columns || is_beside;
            column.top() < px(TOP_BAR) && is_in_column
        });
        let room = Room { max_height: panel_height, beside: Beside::Page };
        let queue_height = self.queue_panel.update(cx, |queue, cx| queue.fit(room, is_queue_above, window, cx));
        let has_queue = self.queue_panel.read(cx).is_shown();
        self.hold_place(if has_queue { queue_height + GAP } else { 0.0 }, is_queue_above);
        let queue = has_queue.then(|| self.queue_panel.clone());
        let side = (is_side_open && !is_beside).then(|| self.side.clone());
        let playlist = self.playlist.read(cx).is_open().then(|| self.playlist.clone());
        let shade = self.shade(window, cx);
        let boxed = |panel: AnyElement| shade.flat(div().rounded(px(PLAYER_RADIUS))).child(panel);
        let chat = has_chat.then(|| {
            let height = self.chat.update(cx, |chat, _| {
                chat.height = panel_height;
                chat.width = if has_two_columns { RELATED_WIDTH } else { primary };
                chat.total_height()
            });
            let style = StyleRefinement::default().w_full().h(px(height));
            boxed(self.chat.clone().cached(style).into_any_element())
        });
        let side = side.map(|side| boxed(side.into_any_element()));
        let queue = queue.map(|queue| boxed(queue.into_any_element()));
        let playlist = playlist.map(|playlist| boxed(playlist.into_any_element()));
        let is_waiting = self.is_waiting();
        let waiting_related = (is_waiting && !hides_related && has_two_columns)
            .then(|| related_placeholder(height, cx.global::<Theme>()));
        let waiting_details = is_waiting.then(|| details_placeholder(primary, cx.global::<Theme>()));
        let related = (self.details.is_some() && !hides_related).then(|| match self.is_related_covered(cx) {
            true => self.render_covered_related(cx.global::<Theme>(), cx),
            false => self.render_related(shade, cx),
        });
        let details = self.details.as_ref().map(|details| self.render_details(details, primary, shade, window, cx));
        let has_context = self.details.is_some() && self.origin == Origin::YouTube && !self.is_title_covered(cx);
        let context = has_context.then(|| {
            let panel = shade.flat(div().rounded(px(PLAYER_RADIUS))).child(self.context.clone());
            div().pt_3().text_spot(drawn(CONTEXT)).child(panel)
        });
        let shop = self.details.as_ref().filter(|_| !hides_shop);
        let shop = shop.and_then(|details| self.render_shop(details, primary, window, cx)).map(|shop| shade.soft(shop));
        // There is no end to them, so for Tab they come after everything else.
        let comments = (self.details.is_some() && !hides_comments)
            .then(|| shade.soft(div()).tab_group().tab_index(1).tab_stop(false).child(self.comments.clone()));
        let saved_comments = self.render_saved_comments(cx.global::<Theme>(), cx).filter(|_| !hides_saved_comments);
        let comments = comments.or_else(|| Some(shade.soft(saved_comments?)));

        // Below the details it would open out of sight.
        let (side_beside, side_below) = if has_two_columns { (side, None) } else { (None, side) };
        let extensions =
            has_extensions.then(|| shade.flat(div().rounded(px(PLAYER_RADIUS))).child(self.extension_cards.clone()));
        let (extensions_beside, extensions_below) =
            if has_two_columns { (extensions, None) } else { (None, extensions) };
        let (chat_beside, chat_below) = if has_two_columns { (chat, None) } else { (None, chat) };
        let place = self.secondary.clone();
        let above_queue = usize::from(extensions_beside.is_some())
            + usize::from(chat_beside.is_some())
            + usize::from(side_beside.is_some());
        let has_secondary = has_two_columns || queue.is_some() || playlist.is_some() || related.is_some();
        let secondary = div()
            .on_children_prepainted(move |children, _, _| place.set(children.get(above_queue).copied()))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(GAP))
            .w(px(if has_two_columns { RELATED_WIDTH } else { primary }))
            .children(extensions_beside)
            .children(chat_beside)
            .children(side_beside)
            .children(queue)
            .children(playlist)
            .children(related)
            .children(waiting_related);
        let column = div().flex().flex_col().flex_none().w(px(primary));
        let (theater, player) = if is_theater { (Some(player), None) } else { (None, Some(player)) };
        let side_below = side_below.map(|side| div().pt_3().child(side));
        let chat_below = chat_below.map(|chat| div().pt_3().child(chat));
        let column = column
            .children(player)
            .children(chat_below)
            .children(side_below)
            .children(details)
            .children(waiting_details)
            .children(extensions_below.map(|cards| div().pt_3().child(cards)))
            .children(context)
            .children(shop);
        let columns = div().flex().gap(px(MARGIN)).w(px(content)).mx_auto().pt(px(TOP)).pb(px(MARGIN));
        let columns = if has_two_columns {
            columns.child(column.children(comments)).child(secondary)
        } else {
            let comments = comments.map(|comments| div().w(px(primary)).child(comments));
            columns.flex_col().child(column).when(has_secondary, |columns| columns.child(secondary)).children(comments)
        };
        let page = div()
            .id("watch-page")
            .size_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .children(theater)
            .child(columns);
        div().relative().size_full().child(page).children(page_scrollbar(&self.scroller(), cx)).into_any_element()
    }
}
