mod clip;
mod moment;
mod remote;

use std::mem::replace;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result};
use ferristube_backend::accounts::{AccountEvent, Accounts, Setup};
use ferristube_backend::{Backend, LeftOff, PastSearches, Word, owner_key, word};
use ferristube_innertube::{FeedKind, ShortLink};
use ferristube_links_sys::{CAN_SHARE, Registry, share};
use ferristube_log::{pause_watch, went_to};
use ferristube_text::{self as text, Text};
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::images::RecentImages;
use ferristube_ui::theme::{Theme, black};
use ferristube_ui::{CreateLink, create_links};
use futures::StreamExt;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, BackGestureEvent, BackGesturePhase, ClipboardItem, Context, DispatchPhase, Div, Entity, Move,
    Pixels, SharedString, StyleRefinement, Subscription, Task, WeakEntity, Window, WindowAppearance, canvas, div,
    moved, point, px, unread,
};
use url::Url;

use crate::account::Deed;
use crate::bell::Bell;
use crate::channel::ChannelPage;
use crate::composer::Composer;
use crate::computers::{Computers, ComputersPage};
use crate::destination::{Destination, PageEvent};
use crate::downloads::{DownloadEvent, DownloadList, DownloadsPage, download_entry};
use crate::drafts::{DraftEvent, Drafts};
use crate::home::{Feed, Home, HomeEvent};
use crate::keys::{listen, scroll};
use crate::language::Language;
use crate::letters;
use crate::list_page::{ListPage, ListPageEvent, Listing};
use crate::motion::{SHEET, Spring};
use crate::notice::Notice;
use crate::notifications_page::NotificationsPage;
use crate::on_air::OnAir;
use crate::own_playlists::OwnPlaylists;
use crate::pages::{Page, Pages};
use crate::piece::{Piece, filled, filled_while};
use crate::play_entries::{Places, play_entries};
use crate::player::{Player, PlayerEvent};
use crate::playlist_form::PlaylistForm;
use crate::playlist_page::PlaylistPage;
use crate::post::{PostPage, Viewer};
use crate::queue_view::{QueueEvent, QueueView};
use crate::remote_player::{RemoteEvent, RemotePlayer};
use crate::search::SearchPage;
use crate::settings::{Seen, Settings};
use crate::settings_page::{SettingsEvent, SettingsPage};
use crate::sheet::{Entry, Menu, Sheet};
use crate::shorts::{ShortChanged, ShortsPage};
use crate::sound_page::SoundPage;
use crate::tabs::{Ground, Marks, Room, Tab, bar_height, tab_bar};
use crate::tools::{Tools, hides};
use crate::topic_page::TopicPage;
use crate::trailer::MainPlayer;
use crate::turn::{Kind, Lean, Shown, Turn};
use crate::tv_form::TvForm;
use crate::updates::{CardResized, UpdateCard, Updates};
use crate::user_extensions::{InstallSheet, UserExtensionEvent, UserExtensions};
use crate::video::Video;
use crate::wide::{RAIL, is_large};
use crate::you::{You, YouEvent};
use crate::{Phone, SharedLinks};

// How far a page follows the back gesture before the finger lets go.
const LEANS: f32 = 0.35;
// What the picture on a computer holds.
const PAIRING: &str = "ferristube://pair/";
// Where a key scrolls, as a share of the height: in a sheet, and on a page, where a small player can lie further down.
const IN_SHEET: f32 = 0.8;
const ON_PAGE: f32 = 0.45;
// How old the newest videos of the subscriptions may be when the app comes back.
const LOOK_AGAIN: Duration = Duration::from_secs(10 * 60);

// The tabs and their pages, with the video over them.
pub struct Shell {
    tab: Tab,
    marks: Marks,
    // The bar with the tabs, and what it was drawn for.
    tab_bar: Entity<Piece<Self>>,
    bar: Option<Bar>,
    home: Entity<Home>,
    subscriptions: Entity<Home>,
    looked: SystemTime,
    you: Entity<You>,
    // Of the tab. It only begins to load once somebody opens it.
    shorts: Entity<ShortsPage>,
    // The Shorts that show, and the ones that did before something came over them.
    showing: Option<WeakEntity<ShortsPage>>,
    resting: Option<WeakEntity<ShortsPage>>,
    pages: Pages,
    accounts: Entity<Accounts>,
    computers: Entity<Computers>,
    remote: Entity<RemotePlayer>,
    queue_view: Entity<QueueView>,
    // Whether a video can go anywhere, which the player has a button for.
    has_players: bool,
    // Before a computer took it over.
    was_playing: bool,
    player: Entity<Player>,
    air: Entity<OnAir>,
    // The bars over and under a Short are dark in every theme.
    dark: Theme,
    has_dark_bars: bool,
    viewer: Entity<Viewer>,
    composer: Entity<Composer>,
    playlist_form: Entity<PlaylistForm>,
    tv_form: Entity<TvForm>,
    bell: Entity<Bell>,
    sheet: Entity<Sheet>,
    // Asks whether to install an extension.
    install: Entity<InstallSheet>,
    // Whether the player's bar shows marks of extensions.
    has_marks: bool,
    notice: Entity<Notice>,
    update_card: Entity<UpdateCard>,
    // While it shows.
    card_height: Pixels,
    images: Entity<RecentImages>,
    back: Option<Back>,
    // From the page that showed before.
    turn: Option<Turn>,
    // Of the page that the back gesture would close.
    lean: Spring,
    is_from_right: bool,
    clip_load: Option<Task<()>>,
    _links: Option<Task<()>>,
    _subscriptions: [Subscription; 13],
}

#[derive(Clone, Copy, PartialEq)]
struct Bar {
    tab: Tab,
    // Dark below a Short, whatever the theme is.
    is_dark: bool,
    // The page goes on behind it.
    is_glass: bool,
    room: Room,
}

// What the back gesture leaves, decided as it begins.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Back {
    Sheet,
    Install,
    Composer,
    Viewer,
    Panel,
    Precise,
    FullScreen,
    Player,
    Queue,
    Remote,
    Page,
    // A sheet over the ones of the tab.
    Shorts,
    Tab,
}

impl Shell {
    pub fn new(links: Option<SharedLinks>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let setup = Setup {
            profile: cx.global::<Phone>().folders.cache.join("sign-in"),
            not_deleted: text::account::NOT_DELETED_PHONE,
            on_arrange: |_, _| {},
        };
        let accounts = cx.new(|cx| Accounts::new(setup, cx));
        let computers = cx.new(|cx| Computers::new(accounts.clone(), cx));
        let home = cx.new(|cx| Home::new(FeedKind::Home, cx));
        let subscriptions = cx.new(|cx| Home::new(FeedKind::Subscriptions, cx));
        let you = cx.new(|cx| You::new(accounts.clone(), cx));
        let air = cx.new(OnAir::new);
        let player = cx.new(|cx| Player::new(air.clone(), window, cx));
        let shorts = cx.new(|cx| ShortsPage::new(None, air.clone(), window, cx));
        cx.set_global(MainPlayer(player.downgrade()));
        let sheet = cx.new(Sheet::new);
        let composer = cx.new(|_| Composer::new());
        let playlist_form = cx.new(PlaylistForm::new);
        cx.observe(&playlist_form, |_, _, cx| cx.notify()).detach();
        let tv_form = cx.new(|cx| TvForm::new(computers.clone(), window, cx));
        cx.observe(&tv_form, |_, _, cx| cx.notify()).detach();
        let viewer = cx.new(|_| Viewer::new());
        let listeners = [
            cx.subscribe_in(&home, window, |this, _, event, window, cx| this.on_home(event, window, cx)),
            cx.subscribe_in(&subscriptions, window, |this, _, event, window, cx| {
                this.on_home(event, window, cx);
                if matches!(event, HomeEvent::Loaded) {
                    this.compare_news(cx);
                }
            }),
            cx.subscribe_in(&you, window, |this, _, event: &YouEvent, window, cx| match event {
                YouEvent::Open(video) => this.open_video(video, window, cx),
                YouEvent::Go(listing) => this.open_list(listing.clone(), window, cx),
                YouEvent::SignIn => this.sign_in(None, cx),
                YouEvent::SignInThere => this.open_computers(window, cx),
                YouEvent::Settings => this.open_settings(window, cx),
                YouEvent::Downloads => this.open_downloads(window, cx),
                YouEvent::Switch => this.offer_accounts(None, cx),
                YouEvent::SignOut => this.accounts.update(cx, |accounts, cx| accounts.sign_out(false, cx)),
            }),
            cx.subscribe_in(&shorts, window, Self::on_page),
            cx.subscribe_in(&composer, window, Self::on_page),
            cx.subscribe(&Drafts::of(cx), |this, _, event, cx| {
                if let DraftEvent::Say(text) = event {
                    this.say(text.clone(), cx);
                }
            }),
            cx.observe(&accounts, |this, _, cx| this.show_picture(cx)),
            cx.subscribe(&accounts, |this, _, event, cx| match event {
                AccountEvent::Notice(text) => this.say(text.clone(), cx),
                AccountEvent::SignIn => {}
                AccountEvent::Changed { .. } => this.follow_account(cx),
            }),
            cx.observe_window_visibility(window, |this, visibility, _, cx| {
                pause_watch(!visibility.is_visible());
                DownloadList::of(cx).update(cx, |list, cx| list.set_away(!visibility.is_visible(), cx));
                // In this order, one that plays on without the screen stays connected.
                this.share_playback(cx);
                this.computers.update(cx, |computers, cx| computers.set_on_screen(visibility.is_visible(), cx));
                if visibility.is_visible() {
                    this.wake(cx);
                } else {
                    this.pages.rest(this.tab, cx);
                    Drafts::of(cx).update(cx, |drafts, _| drafts.flush());
                    OwnPlaylists::of(cx).update(cx, OwnPlaylists::release);
                }
            }),
            cx.subscribe_in(&player, window, |this, _, event: &PlayerEvent, window, cx| match event {
                // It would take the place of this one once it's there.
                PlayerEvent::Opened => this.clip_load = None,
                PlayerEvent::Moved => {
                    if let Some(Page::Downloads(page)) = this.pages.top(this.tab) {
                        page.update(cx, DownloadsPage::look_again);
                    }
                    cx.notify();
                }
                PlayerEvent::Say(text) => this.say(text.clone(), cx),
                PlayerEvent::Menu(menu) => this.sheet.update(cx, |sheet, cx| sheet.open(menu.clone(), cx)),
                PlayerEvent::Renew(menu) => {
                    this.sheet.update(cx, |sheet, cx| sheet.renew(menu.clone(), cx));
                }
                PlayerEvent::Needs(deed) => this.ask_to_sign_in(*deed, cx),
                PlayerEvent::Write(writing) => {
                    this.composer.update(cx, |composer, cx| composer.open(writing.as_ref().clone(), window, cx));
                }
                PlayerEvent::Go(page) => this.go(page.clone(), window, cx),
            }),
            cx.observe_global::<Tools>(Self::follow_tools),
            cx.observe_global::<Language>(Self::follow_language),
            cx.observe_window_appearance(window, |this, window, cx| {
                // Over a Short, it only says what the app itself has asked for.
                if !this.has_dark_bars {
                    Settings::show_appearance(window.appearance(), cx);
                }
            }),
        ];
        cx.subscribe_in(&DownloadList::of(cx), window, Self::on_download).detach();
        let extensions = UserExtensions::of(cx);
        cx.observe(&extensions, |this, extensions, cx| this.follow_extensions(&extensions, cx)).detach();
        cx.subscribe(&extensions, |this, _, event: &UserExtensionEvent, cx| {
            if let UserExtensionEvent::Notice(text) = event {
                this.say(text.clone(), cx);
            }
        })
        .detach();
        letters::follow(window, cx);
        listen(cx).detach();
        let whole = window.window_handle();
        cx.on_text_scale_factor_change(move |cx| {
            let _ = whole.update(cx, |_, window, cx| letters::follow(window, cx));
        })
        .detach();
        cx.subscribe_in(&computers, window, Self::on_computer_event).detach();
        cx.observe(&computers, |this, computers, cx| {
            this.share_playback(cx);
            let has_players = computers.read(cx).has_players();
            if replace(&mut this.has_players, has_players) != has_players {
                this.player.update(cx, |_, cx| cx.notify());
            }
            cx.notify();
        })
        .detach();
        cx.observe(&player, |this, _, cx| this.share_playback(cx)).detach();
        cx.subscribe(&shorts, |this, _, _: &ShortChanged, cx| this.share_playback(cx)).detach();
        let queue = player.read(cx).queue().clone();
        cx.observe(&queue, |this, _, cx| this.share_queue(cx)).detach();
        let links = links.map(|mut links| {
            cx.spawn_in(window, async move |this, cx| {
                while let Some(link) = links.next().await {
                    if this.update_in(cx, |this, window, cx| this.open_link(&link, window, cx)).is_err() {
                        return;
                    }
                }
            })
        });
        let images = cx.new(|_| RecentImages::default());
        let (whole, unused) = (window.window_handle(), images.downgrade());
        // The app is put aside, and the system ends those first that take up the most.
        let let_go = move |cx: &mut App| {
            let _ = whole.update(cx, |_, window, cx| unused.update(cx, |images, cx| images.let_go(window, cx)));
        };
        cx.on_memory_warning(let_go).detach();
        let remote = cx.new(|cx| RemotePlayer::new(computers.clone(), cx));
        cx.subscribe(&remote, |this, _, RemoteEvent::Queue(target), cx| {
            this.queue_view.update(cx, |view, cx| view.open(Some(*target), cx));
        })
        .detach();
        let notice = cx.new(Notice::new);
        let whole = cx.weak_entity();
        let update_card = cx.new(|cx| UpdateCard::new(whole, window, cx));
        cx.observe(&remote, |this, _, cx| this.stack(cx)).detach();
        cx.subscribe(&update_card, |this, _, CardResized(height), cx| {
            this.card_height = *height;
            this.stack(cx);
        })
        .detach();
        cx.observe(&Updates::of(cx), |this, updates, cx| {
            let has_update = updates.read(cx).has_news();
            if replace(&mut this.marks.has_update, has_update) != has_update {
                cx.notify();
            }
        })
        .detach();
        let queue_view = cx.new(|cx| QueueView::new(computers.clone(), player.clone(), cx));
        cx.subscribe(&queue_view, |this, _, event, cx| match event {
            QueueEvent::Open(video) => this.play(video.clone(), 0.0, cx),
            QueueEvent::Menu(menu) => this.sheet.update(cx, |sheet, cx| sheet.open(menu.clone(), cx)),
        })
        .detach();
        cx.set_global(Places { computers: computers.downgrade(), queue: queue_view.downgrade() });
        let mut this = Self {
            tab: Tab::default(),
            marks: Marks::default(),
            tab_bar: Piece::new(Self::render_tabs, cx),
            bar: None,
            home,
            subscriptions,
            looked: SystemTime::now(),
            you,
            shorts,
            showing: None,
            resting: None,
            pages: Pages::default(),
            accounts,
            computers,
            remote,
            queue_view,
            has_players: false,
            was_playing: false,
            player,
            air,
            dark: Theme::new(WindowAppearance::Dark, cx),
            has_dark_bars: false,
            viewer,
            composer,
            playlist_form,
            tv_form,
            bell: cx.new(Bell::new),
            sheet,
            install: cx.new(|_| InstallSheet::new()),
            has_marks: false,
            notice,
            update_card,
            card_height: px(0.0),
            images,
            back: None,
            turn: None,
            lean: Spring::at(0.0),
            is_from_right: false,
            clip_load: None,
            _links: links,
            _subscriptions: listeners,
        };
        this.show_picture(cx);
        this.follow_tools(cx);
        this
    }

    fn follow_tools(&mut self, cx: &mut Context<Self>) {
        self.marks.has_shorts = !hides(Part::ShortsInGuide, cx);
        self.marks.has_create = !hides(Part::CreateButton, cx);
        if !self.marks.has_shorts && self.tab == Tab::Shorts {
            self.tab = Tab::Home;
        }
        cx.notify();
    }

    fn on_home(&mut self, event: &HomeEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            HomeEvent::Open(video) => self.open_video(video, window, cx),
            HomeEvent::Page(event) => self.on_page_event(event, window, cx),
            HomeEvent::Bell => self.open_notifications(window, cx),
            HomeEvent::Menu(video) => self.offer(video, cx),
            HomeEvent::Search => self.open_search(None, window, cx),
            HomeEvent::Turn(feed) => self.turn_to_feed(*feed, cx),
            HomeEvent::Offer(menu) => self.sheet.update(cx, |sheet, cx| sheet.open(menu.clone(), cx)),
            HomeEvent::Comments(video) => {
                self.play(video.clone(), 0.0, cx);
                let watch = self.player.read(cx).watch().clone();
                watch.update(cx, |watch, cx| watch.show_comments(cx));
            }
            HomeEvent::Save(video) => self.on_page_event(&PageEvent::Save(video.id.clone()), window, cx),
            HomeEvent::Needs(deed) => self.ask_to_sign_in(*deed, cx),
            HomeEvent::Say(text) => self.say(text.clone(), cx),
            HomeEvent::Channel(id) => self.go(Destination::channel(id.to_string()), window, cx),
            HomeEvent::Loaded => {}
            HomeEvent::Downloads => self.open_downloads(window, cx),
            HomeEvent::SignIn => self.sign_in(None, cx),
        }
    }

    // Another name in the row on top of Home.
    fn turn_to_feed(&mut self, feed: Feed, cx: &mut Context<Self>) {
        if feed == Feed::Subscriptions {
            return self.open_tab(Tab::Subscriptions, cx);
        }
        self.home.update(cx, |home, cx| home.show_feed(feed, cx));
        if self.tab != Tab::Home {
            self.open_tab(Tab::Home, cx);
        }
    }

    // Everything here belongs to whoever is signed in.
    fn follow_account(&mut self, cx: &mut Context<Self>) {
        let backend = cx.global::<Backend>().clone();
        LeftOff::beside(&Settings::file(cx), cx).follow_account(&backend);
        PastSearches::beside(&Settings::file(cx), cx).follow_account(&backend);
        OwnPlaylists::of(cx).update(cx, OwnPlaylists::drop_unsent);
        self.pages = Pages::default();
        self.set_news(false, cx);
        self.bell.update(cx, Bell::start_over);
        self.start_over(cx);
    }

    // The video goes on.
    fn follow_language(&mut self, cx: &mut Context<Self>) {
        self.pages.drop_youtube();
        self.start_over(cx);
    }

    // Asks YouTube for everything that it has sent, once more.
    fn start_over(&mut self, cx: &mut Context<Self>) {
        self.looked = SystemTime::now();
        self.home.update(cx, Home::start);
        self.subscriptions.update(cx, Home::start);
        self.player.update(cx, Player::follow_account);
        self.shorts.update(cx, ShortsPage::start_over);
        self.you.update(cx, |you, cx| {
            you.forget(cx);
            if self.tab == Tab::You {
                you.load(cx);
            }
        });
        cx.notify();
    }

    fn show_picture(&mut self, cx: &mut Context<Self>) {
        self.marks.picture = self.accounts.read(cx).current().and_then(|entry| entry.photo.clone());
        cx.notify();
    }

    // The app was put aside, and the phone may have slept.
    fn wake(&mut self, cx: &mut Context<Self>) {
        Language::follow(cx);
        self.accounts.update(cx, |accounts, cx| accounts.wake(cx));
        self.bell.update(cx, Bell::ask);
        Updates::of(cx).update(cx, Updates::wake);
        let is_old = self.looked.elapsed().is_ok_and(|age| age > LOOK_AGAIN);
        if is_old && self.tab != Tab::Subscriptions && self.accounts.read(cx).is_signed_in() {
            self.looked = SystemTime::now();
            self.subscriptions.update(cx, Home::start);
        }
    }

    fn set_news(&mut self, has_news: bool, cx: &mut Context<Self>) {
        if self.marks.has_news != has_news {
            self.marks.has_news = has_news;
            self.home.update(cx, |home, cx| home.set_news(has_news, cx));
        }
    }

    // Whether there is a video that the person hasn't had a chance to see.
    fn compare_news(&mut self, cx: &mut Context<Self>) {
        let Some(who) = cx.global::<Backend>().youtube.account().identity() else { return };
        let Some(newest) = self.subscriptions.read(cx).newest() else { return };
        let now = Seen { owner: owner_key(&who), video: newest.into() };
        let seen = cx.global::<Settings>().seen.as_ref().filter(|seen| seen.owner == now.owner);
        let is_known = seen.is_none_or(|seen| *seen == now);
        self.set_news(!is_known && self.tab != Tab::Subscriptions, cx);
        if !self.marks.has_news && cx.global::<Settings>().seen.as_ref() != Some(&now) {
            Settings::change(|settings| settings.seen = Some(now), cx);
        }
        cx.notify();
    }

    fn open_list(&mut self, listing: Listing, window: &mut Window, cx: &mut Context<Self>) {
        if let Listing::Playlist { id, .. } = listing {
            return self.go(Destination::Playlist(id), window, cx);
        }
        let page = cx.new(|cx| ListPage::new(listing, cx));
        let events = cx.subscribe_in(&page, window, |this, _, event: &ListPageEvent, window, cx| match event {
            ListPageEvent::Open(video) => this.open_video(video, window, cx),
            ListPageEvent::Menu(video) => this.offer(video, cx),
            ListPageEvent::Go(listing) => this.open_list(listing.clone(), window, cx),
            ListPageEvent::Back => this.close_page(window, cx),
        });
        self.open_page(Page::List(page), None, [events], cx);
        cx.notify();
    }

    fn open_search(&mut self, query: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let from = query.clone().map(Destination::Search);
        let page = cx.new(|cx| SearchPage::new(query, window, cx));
        let events = cx.subscribe_in(&page, window, Self::on_page);
        self.open_page(Page::Search(page), from, [events], cx);
        cx.notify();
    }

    // Wherever a link leads. The video makes room for a page, as it's over all of them.
    fn go(&mut self, to: Destination, window: &mut Window, cx: &mut Context<Self>) {
        self.clip_load = None;
        went_to(to.kind());
        let to = match to.video() {
            Ok((video, start)) => return self.play(video, start, cx),
            Err(Destination::Outside(address)) => return self.open_outside(&address, cx),
            Err(Destination::Short(link)) if cx.global::<Tools>().tidy().opens_shorts_as_videos => {
                return self.play(Rc::new(Video::with_id(link.video_id)), 0.0, cx);
            }
            Err(Destination::Short(link)) => return self.open_short(link, window, cx),
            Err(Destination::Clip(id)) => return self.open_clip(id, cx),
            Err(to) => to,
        };
        window.blur(cx);
        self.player.update(cx, |player, cx| {
            if player.is_full() {
                player.set_full(false, cx);
            }
            if player.is_whole() {
                player.shrink(cx);
            }
        });
        cx.notify();
        if self.pages.is_at(self.tab, &to) {
            return;
        }
        let from = Some(to.clone());
        let (page, events) = match to {
            Destination::Channel { id, tab } => {
                let page = cx.new(|cx| ChannelPage::new(id, tab, window, cx));
                let events = cx.subscribe_in(&page, window, Self::on_page);
                (Page::Channel(page), events)
            }
            Destination::Playlist(id) => {
                let page = cx.new(|cx| PlaylistPage::new(id, cx));
                let events = cx.subscribe_in(&page, window, Self::on_page);
                (Page::Playlist(page), events)
            }
            Destination::Post(link) => {
                let page = cx.new(|cx| PostPage::new(link, cx));
                let events = cx.subscribe_in(&page, window, Self::on_page);
                (Page::Post(page), events)
            }
            Destination::Explore(topic) => {
                let page = cx.new(|cx| TopicPage::new(topic, cx));
                let events = cx.subscribe_in(&page, window, Self::on_page);
                (Page::Topic(page), events)
            }
            Destination::Sound(sound) => {
                let page = cx.new(|cx| SoundPage::new(sound, cx));
                let events = cx.subscribe_in(&page, window, Self::on_page);
                (Page::Sound(page), events)
            }
            Destination::Search(query) => return self.open_search(Some(query), window, cx),
            Destination::List(listing) if self.accounts.read(cx).is_signed_in() => {
                return self.open_list(listing, window, cx);
            }
            // Whose page offers to sign in.
            Destination::List(_) => return self.go(Destination::Tab(Tab::You), window, cx),
            Destination::Tab(tab) => {
                self.pages.rest(self.tab, cx);
                self.turn_to(tab);
                self.pages.clear(tab);
                return self.show_tab(cx);
            }
            Destination::Video { .. } | Destination::Short(_) | Destination::Outside(_) | Destination::Clip(_) => {
                return;
            }
        };
        self.open_page(page, from, [events], cx);
    }

    // Seeing the list is what makes them seen.
    fn open_notifications(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.accounts.read(cx).is_signed_in() {
            return self.ask_to_sign_in(Deed::Notifications, cx);
        }
        let page = cx.new(NotificationsPage::new);
        let events = cx.subscribe_in(&page, window, Self::on_page);
        self.open_page(Page::Notifications(page), None, [events], cx);
        self.bell.update(cx, Bell::see);
        cx.notify();
    }

    fn on_page<T: 'static>(
        &mut self,
        page: &Entity<T>,
        event: &PageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Somebody looks at another page by now, which has to stay.
        if matches!(event, PageEvent::Leave) && self.pages.drop_covered(self.tab, page.entity_id()) {
            return;
        }
        self.on_page_event(event, window, cx);
    }

    fn on_page_event(&mut self, event: &PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PageEvent::Open(video) => {
                // Its field can have the keyboard.
                window.blur(cx);
                self.open_video(video, window, cx);
            }
            PageEvent::Offer(video) => self.offer(video, cx),
            PageEvent::OfferWith(video, entries) => self.offer_with(video, entries.clone(), cx),
            PageEvent::Go(to) => self.go(to.clone(), window, cx),
            PageEvent::Search => self.open_search(None, window, cx),
            PageEvent::Save(id) => {
                let watch = self.player.read(cx).watch().clone();
                watch.update(cx, |watch, cx| watch.save(id.clone(), cx));
            }
            PageEvent::Menu(menu) => self.sheet.update(cx, |sheet, cx| sheet.open(menu.clone(), cx)),
            PageEvent::Write(writing) => {
                self.composer.update(cx, |composer, cx| composer.open(writing.as_ref().clone(), window, cx));
            }
            PageEvent::Pictures(pictures, at) => {
                self.viewer.update(cx, |viewer, cx| viewer.open(pictures.clone(), *at, cx));
            }
            PageEvent::Say(text) => self.say(text.clone(), cx),
            PageEvent::Needs(deed) => self.ask_to_sign_in(*deed, cx),
            PageEvent::Leave => self.close_page(window, cx),
        }
    }

    fn shown(&self) -> Shown {
        self.pages.top(self.tab).map_or(Shown::Tab(self.tab), |page| Shown::Page(page.clone()))
    }

    fn open_page(
        &mut self,
        page: Page,
        from: Option<Destination>,
        events: impl IntoIterator<Item = Subscription>,
        cx: &mut App,
    ) {
        // One that just turned to this tab as well leaves the page that was there before.
        let left = self.turn.take().filter(|turn| turn.kind == Kind::Tab && !turn.is_over(cx)).map(|turn| turn.from);
        let left = left.unwrap_or_else(|| self.shown());
        self.pages.open(self.tab, page, from, events, cx);
        let kind = if self.shown().slides() { Kind::SlideIn } else { Kind::Page };
        self.turn = Some(Turn::new(kind, left, Lean::default()));
    }

    fn close_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Its field can have the keyboard.
        window.blur(cx);
        let lean = Lean { share: self.lean.value(), is_from_right: self.is_from_right };
        self.lean = Spring::at(0.0);
        self.is_from_right = false;
        if let Some(page) = self.pages.close(self.tab).map(Shown::Page) {
            let kind = if page.slides() { Kind::SlideOut } else { Kind::Page };
            self.turn = Some(Turn::new(kind, page, lean));
        }
        cx.notify();
    }

    fn turn_to(&mut self, tab: Tab) {
        if tab != self.tab {
            went_to(Destination::Tab(tab).kind());
            self.turn = Some(Turn::new(Kind::Tab, self.shown(), Lean::default()));
            self.lean = Spring::at(0.0);
            self.tab = tab;
        }
    }

    fn open_outside(&self, address: &str, cx: &mut Context<Self>) {
        let url = Url::parse(address).ok().filter(|url| matches!(url.scheme(), "http" | "https"));
        let opened = url.context("it isn't one of the web").and_then(|url| Registry::SYSTEM.open(&url, None));
        if let Err(error) = opened {
            log::warn!("a link wasn't opened: {error:#}");
            self.say(text::phone::LINK_NOT_OPENED.get(), cx);
        }
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.new(SettingsPage::new);
        let events = [
            cx.subscribe_in(&page, window, Self::on_page),
            cx.subscribe_in(&page, window, |this, _, event: &SettingsEvent, window, cx| match event {
                SettingsEvent::Computers => this.open_computers(window, cx),
                SettingsEvent::Install(path) => this.offer_file(path.clone(), cx),
                SettingsEvent::Refuse(reason) => {
                    this.install.update(cx, |install, cx| install.refuse(reason.clone(), cx));
                    cx.notify();
                }
            }),
        ];
        self.open_page(Page::Settings(page), None, events, cx);
        cx.notify();
    }

    fn open_computers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.player.update(cx, |player, cx| {
            if player.is_whole() {
                player.shrink(cx);
            }
        });
        self.pages.rest(self.tab, cx);
        self.turn_to(Tab::You);
        if !matches!(self.pages.top(Tab::You), Some(Page::Computers(_))) {
            let page = cx.new(|cx| ComputersPage::new(self.computers.clone(), cx));
            let events = cx.subscribe_in(&page, window, Self::on_page);
            self.open_page(Page::Computers(page), None, [events], cx);
        }
        cx.notify();
    }

    fn open_downloads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        self.player.update(cx, |player, cx| {
            if player.is_full() {
                player.set_full(false, cx);
            }
            if player.is_whole() {
                player.shrink(cx);
            }
        });
        self.pages.rest(self.tab, cx);
        self.turn_to(Tab::You);
        if !matches!(self.pages.top(Tab::You), Some(Page::Downloads(_))) {
            let page = cx.new(DownloadsPage::new);
            let events = cx.subscribe_in(&page, window, Self::on_page);
            self.open_page(Page::Downloads(page), None, [events], cx);
        }
        cx.notify();
    }

    fn on_download(
        &mut self,
        list: &Entity<DownloadList>,
        event: &DownloadEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            DownloadEvent::Say(text) => self.say(text.clone(), cx),
            DownloadEvent::Menu(menu) => self.sheet.update(cx, |sheet, cx| sheet.open(menu.clone(), cx)),
            DownloadEvent::Renew(menu) => {
                let is_open = self.sheet.update(cx, |sheet, cx| sheet.renew(menu.clone(), cx) || sheet.is_open());
                if !is_open {
                    list.update(cx, |list, _| list.stop_asking());
                }
            }
            DownloadEvent::Needs(deed) => self.ask_to_sign_in(*deed, cx),
            DownloadEvent::Play(video) => self.play(video.clone(), 0.0, cx),
            DownloadEvent::Open => self.open_downloads(window, cx),
        }
    }

    // Any website can open such a link, so nothing happens before the person has said so.
    fn offer_to_pair(&mut self, code: String, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let pair = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.open_computers(window, cx);
                this.computers.update(cx, |computers, cx| computers.enter_code(&code, cx));
            });
        };
        let menu = Menu {
            title: Some(text::phone::PAIR_QUESTION.get().into()),
            entries: vec![Entry::new(Icon::Devices, text::phone::PAIR.get(), Rc::new(pair))],
            ..Menu::default()
        };
        self.sheet.update(cx, |sheet, cx| sheet.open(menu, cx));
    }

    // The saved accounts come first.
    fn sign_in(&mut self, title: Option<Text>, cx: &mut Context<Self>) {
        let accounts = self.accounts.read(cx);
        if accounts.is_signing_in() {
            return;
        }
        if title.is_some() || !accounts.groups.is_empty() {
            self.offer_accounts(title, cx);
        } else {
            self.accounts.update(cx, |accounts, cx| accounts.sign_in(cx));
        }
    }

    fn offer_accounts(&mut self, title: Option<Text>, cx: &mut Context<Self>) {
        let accounts = self.accounts.read(cx);
        let mut entries = Vec::new();
        for group in &accounts.groups {
            for entry in &group.entries {
                let (accounts, session, key) = (self.accounts.clone(), group.session, entry.key.clone());
                let (is_ended, is_current) = (group.is_ended, entry.is_current);
                let act = move |_: &mut Window, cx: &mut App| {
                    accounts.update(cx, |accounts, cx| {
                        if is_ended {
                            accounts.sign_in(cx);
                        } else if !is_current {
                            accounts.switch(session, key.clone(), cx);
                        }
                    });
                };
                let person = Entry::person(entry.name.clone(), entry.photo.clone(), Rc::new(act));
                let detail = entry.handle.clone().or_else(|| group.email.clone());
                entries.push(match detail {
                    _ if is_ended => person.set_to(text::account::SIGNED_OUT_STATE.get()),
                    _ if is_current => person.set_to(text::account::SIGNED_IN_STATE.get()),
                    Some(detail) => person.set_to(detail),
                    None => person,
                });
            }
        }
        // One that Google ended is still remembered.
        let has_others = accounts.groups.len() > 1 || !accounts.is_signed_in() && !entries.is_empty();
        let act = |act: fn(&mut Accounts, &mut Context<Accounts>)| {
            let accounts = self.accounts.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| accounts.update(cx, act))
        };
        let add = if entries.is_empty() { word(Word::SignIn, cx) } else { text::account::ADD.get().into() };
        entries.push(Entry::new(Icon::AddAccount, add, act(Accounts::sign_in)));
        let this = cx.weak_entity();
        let there = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.open_computers(window, cx));
        };
        entries.push(Entry::new(Icon::Devices, text::account::SIGN_IN_WITH_COMPUTER.get(), Rc::new(there)));
        if has_others {
            let sign_out = act(|accounts, cx| accounts.sign_out(true, cx));
            entries.push(Entry::new(Icon::SignOut, text::account::SIGN_OUT_ALL.get(), sign_out));
        }
        let menu = Menu { title: Some(title.unwrap_or(text::account::LIST).get().into()), entries, ..Menu::default() };
        self.sheet.update(cx, |sheet, cx| sheet.open(menu, cx));
    }

    fn open_short(&mut self, link: ShortLink, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        self.clip_load = None;
        let from = Destination::Short(link.clone());
        self.close_player(cx);
        if !self.pages.is_at(self.tab, &from) {
            let page = cx.new(|cx| ShortsPage::new(Some(link), self.air.clone(), window, cx));
            cx.subscribe(&page, |this, _, _: &ShortChanged, cx| this.share_playback(cx)).detach();
            let events = cx.subscribe_in(&page, window, Self::on_page);
            self.open_page(Page::Shorts(page), Some(from), [events], cx);
        }
        cx.notify();
    }

    fn close_player(&mut self, cx: &mut Context<Self>) {
        self.player.update(cx, |player, cx| {
            if player.is_full() {
                player.set_full(false, cx);
            }
            if player.is_there() {
                player.close(cx);
            }
        });
    }

    // The Shorts that the person looks at, if nothing lies over them.
    fn visible_shorts(&self, cx: &App) -> Option<&Entity<ShortsPage>> {
        if self.player.read(cx).is_whole() {
            return None;
        }
        match self.pages.top(self.tab) {
            Some(Page::Shorts(page)) => Some(page),
            None if self.tab == Tab::Shorts => Some(&self.shorts),
            _ => None,
        }
    }

    // Only one of them plays, and only until something else comes over it. A video ends where they begin.
    fn follow_shorts(&mut self, cx: &mut Context<Self>) {
        let now = self.visible_shorts(cx).map(Entity::downgrade);
        if now == self.showing {
            return;
        }
        let before = replace(&mut self.showing, now.clone());
        if let Some(before) = before {
            let _ = before.update(cx, ShortsPage::rest);
            // It keeps its picture. One that rested longer has to load its own again.
            if let Some(old) = self.resting.replace(before.clone()).filter(|old| *old != before) {
                let _ = old.update(cx, ShortsPage::close_video);
            }
        }
        if let Some(now) = now {
            self.close_player(cx);
            let _ = now.update(cx, ShortsPage::show);
        }
        self.share_playback(cx);
        cx.notify();
    }

    // Over a Short or a picture, the clock and the battery are white in every theme.
    fn follow_bars(&mut self, are_dark: bool, cx: &mut Context<Self>) {
        self.has_dark_bars = are_dark;
        if are_dark {
            cx.set_window_appearance(Some(WindowAppearance::Dark));
        } else {
            Settings::tell_appearance(cx);
        }
    }

    // A Short goes on to the next ones, unless it's a part of a playlist.
    fn open_video(&mut self, video: &Rc<Video>, window: &mut Window, cx: &mut Context<Self>) {
        let plays_short = video.playlist.is_none() && !cx.global::<Tools>().tidy().opens_shorts_as_videos;
        match video.short.as_ref().filter(|_| plays_short) {
            Some(link) => self.open_short(link.as_ref().clone(), window, cx),
            None => self.play(video.clone(), 0.0, cx),
        }
    }

    fn play(&mut self, video: Rc<Video>, start: f64, cx: &mut Context<Self>) {
        self.rest_shorts(cx);
        self.player.update(cx, |player, cx| player.open(video, start, cx));
    }

    // Some phones can't decode more videos at once than the player needs.
    fn rest_shorts(&mut self, cx: &mut Context<Self>) {
        if let Some(resting) = self.resting.take() {
            let _ = resting.update(cx, ShortsPage::close_video);
        }
    }

    // Signing in begins here, wherever in the app someone needs it.
    fn ask_to_sign_in(&mut self, deed: Deed, cx: &mut Context<Self>) {
        if !self.accounts.read(cx).is_signed_in() {
            self.sign_in(Some(deed.question()), cx);
        }
    }

    fn follow_extensions(&mut self, extensions: &Entity<UserExtensions>, cx: &mut Context<Self>) {
        let has_marks = extensions.read(cx).markers().next().is_some();
        if replace(&mut self.has_marks, has_marks) || has_marks {
            self.player.update(cx, |_, cx| cx.notify());
        }
    }

    // A file from another app, or one that was picked.
    fn offer_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let is_extension = path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("ferristube"));
        if !is_extension {
            return self.say(text::phone::ONLY_OWN_EXTENSIONS.get(), cx);
        }
        if self.sheet.read(cx).is_open() {
            self.sheet.update(cx, Sheet::close);
        }
        self.install.update(cx, |install, cx| install.open(path, cx));
        cx.notify();
    }

    // What comes up above the tabs, one over the other.
    fn stack(&self, cx: &mut Context<Self>) {
        let (remote, card) = (self.remote.read(cx).height(), self.card_height);
        self.update_card.update(cx, |update_card, cx| update_card.stay_above(remote, cx));
        self.notice.update(cx, |notice, cx| notice.stay_above(remote + card, cx));
    }

    fn say(&self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notice.update(cx, |notice, cx| notice.say(text, cx));
    }

    // From another app, which often has words around the link.
    pub fn open_link(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        if Path::new(text).has_root() {
            return self.offer_file(text.into(), cx);
        }
        if let Some(code) = text.split_whitespace().find(|word| word.starts_with(PAIRING)) {
            return self.offer_to_pair(code.to_owned(), cx);
        }
        match text.split_whitespace().find_map(Destination::at) {
            Some(to) => self.go(to, window, cx),
            None => self.say(text::phone::CANNOT_OPEN_LINK.get(), cx),
        }
    }

    fn open_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let left = self.shown();
        if tab != self.tab {
            self.pages.rest(self.tab, cx);
            self.turn_to(tab);
        } else if self.pages.clear(tab) {
            self.turn = Some(Turn::new(Kind::Page, left, Lean::default()));
        } else {
            match tab {
                Tab::Home => self.home.update(cx, Home::go_up),
                Tab::Subscriptions => self.subscriptions.update(cx, Home::go_up),
                Tab::Shorts => self.shorts.update(cx, ShortsPage::start_over),
                Tab::You => {}
            }
        }
        self.show_tab(cx);
    }

    fn show_tab(&mut self, cx: &mut Context<Self>) {
        match self.tab {
            Tab::Subscriptions => self.compare_news(cx),
            Tab::You => self.you.update(cx, You::load),
            Tab::Home | Tab::Shorts => {}
        }
        cx.notify();
    }

    fn offer(&mut self, video: &Rc<Video>, cx: &mut Context<Self>) {
        self.offer_with(video, Vec::new(), cx);
    }

    fn offer_with(&mut self, video: &Rc<Video>, others: Vec<Entry>, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let entry = |icon, name: SharedString, act: fn(&Video, &mut App) -> Result<()>, trouble: Text| {
            let (video, this) = (video.clone(), this.clone());
            let act = move |_: &mut Window, cx: &mut App| {
                if let Err(error) = act(&video, cx) {
                    log::warn!("{} {error:#}", trouble.english());
                    let _ = this.update(cx, |this, cx| this.say(trouble.get(), cx));
                }
            };
            Entry::new(icon, name, Rc::new(act))
        };
        // For a mix, these would only go for its first video.
        let is_mix = video.is_mix();
        let mut entries = if is_mix { Vec::new() } else { play_entries(video, cx) };
        if CAN_SHARE {
            entries.push(entry(Icon::Share, word(Word::Share, cx), share_video, text::watch::SHARE_FAILED));
        }
        if !is_mix {
            let (watch, id) = (self.player.read(cx).watch().clone(), video.id.clone());
            let save = move |_: &mut Window, cx: &mut App| watch.update(cx, |watch, cx| watch.save(id.clone(), cx));
            entries.push(Entry::new(Icon::Save, word(Word::SaveToPlaylist, cx), Rc::new(save)));
            entries.extend(download_entry(video, cx));
        }
        if let Some(id) = video.channel_id.clone() {
            let this = cx.weak_entity();
            let go = move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.go(Destination::channel(id.to_string()), window, cx));
            };
            entries.push(Entry::new(Icon::Account, text::watch::GO_TO_CHANNEL.get(), Rc::new(go)));
        }
        entries.push(entry(Icon::Copy, text::common::COPY_LINK.get().into(), copy_link, text::phone::LINK_NOT_COPIED));
        entries.push(entry(
            Icon::External,
            text::common::OPEN_IN_BROWSER.get().into(),
            open_outside,
            text::phone::NO_BROWSER,
        ));
        entries.extend(others);
        self.sheet.update(cx, |sheet, cx| sheet.open(Menu { entries, ..Menu::default() }, cx));
    }

    // YouTube only lets people do these on its website.
    fn offer_to_create(&mut self, cx: &mut Context<Self>) {
        let channel = self.accounts.read(cx).current().and_then(|entry| entry.channel_id.clone());
        let entries = create_links(channel).map(|CreateLink { icon, label, url }| {
            let this = cx.weak_entity();
            let open = move |_: &mut Window, cx: &mut App| {
                let opened = Url::parse(&url).map_err(Into::into).and_then(|url| Registry::SYSTEM.open(&url, None));
                if let Err(error) = opened {
                    log::warn!("{label}: {error:#}");
                    let _ = this.update(cx, |this, cx| this.say(text::phone::NO_BROWSER.get(), cx));
                }
            };
            Entry::new(icon, label, Rc::new(open)).set_to(text::watch::ON_WEBSITE.get())
        });
        let menu =
            Menu { title: Some(text::phone::CREATE.get().into()), entries: entries.collect(), ..Menu::default() };
        self.sheet.update(cx, |sheet, cx| sheet.open(menu, cx));
    }

    fn has_form(&self, cx: &App) -> bool {
        self.playlist_form.read(cx).is_open() || self.tv_form.read(cx).is_open()
    }

    fn way_back(&self, cx: &App) -> Option<Back> {
        if self.sheet.read(cx).is_open() {
            Some(Back::Sheet)
        } else if self.install.read(cx).is_open() {
            Some(Back::Install)
        } else if self.composer.read(cx).is_open() || self.has_form(cx) {
            Some(Back::Composer)
        } else if self.viewer.read(cx).is_open() {
            Some(Back::Viewer)
        } else if self.queue_view.read(cx).is_open() {
            Some(Back::Queue)
        } else if self.player.read(cx).is_precise() {
            Some(Back::Precise)
        } else if self.player.read(cx).is_full() {
            Some(Back::FullScreen)
        } else if self.player.read(cx).is_whole() {
            let has_panel = self.player.read(cx).watch().read(cx).has_panel();
            Some(if has_panel { Back::Panel } else { Back::Player })
        } else if self.remote.read(cx).is_open() {
            Some(Back::Remote)
        } else {
            match self.tab {
                tab if self.pages.top(tab).is_some() => Some(Back::Page),
                Tab::Shorts if self.shorts.read(cx).has_panel() => Some(Back::Shorts),
                Tab::Home => None,
                _ => Some(Back::Tab),
            }
        }
    }

    // On a keyboard, while nobody writes. Returns whether it means something here.
    pub fn press_key(&mut self, key: &str, window: &Window, cx: &mut Context<Self>) -> bool {
        let size = window.viewport_size();
        let at = |height: f32| point(size.width / 2.0, size.height * height);
        if self.sheet.read(cx).is_open() {
            return scroll(key, at(IN_SHEET), window, cx);
        }
        let is_covered = self.composer.read(cx).is_open() || self.install.read(cx).is_open();
        if is_covered || self.viewer.read(cx).is_open() {
            return false;
        }
        if let Some(shorts) = self.visible_shorts(cx).cloned() {
            return shorts.update(cx, |shorts, cx| shorts.press_key(key, cx));
        }
        let is_for_video = self.player.update(cx, |player, cx| player.press_key(key, cx));
        if is_for_video || self.player.read(cx).is_full() {
            return is_for_video;
        }
        let below_video = self.player.read(cx).middle_of_page(window);
        scroll(key, below_video.unwrap_or_else(|| at(ON_PAGE)), window, cx)
    }

    pub fn on_back(&mut self, event: &BackGestureEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.phase == BackGesturePhase::Started {
            self.back = self.way_back(cx);
            // Says that the app takes it. Otherwise the system leaves the app.
            if self.back.is_some() {
                window.prevent_default();
            } else {
                // An earlier gesture without an end can have kept it on.
                cx.notify();
            }
        }
        let Some(back) = self.back else { return };
        let (share, is_over) = match event.phase {
            BackGesturePhase::Started => return,
            BackGesturePhase::Progressed => (event.progress, false),
            BackGesturePhase::Committed => (1.0, true),
            BackGesturePhase::Cancelled => (0.0, true),
        };
        let leaves = is_over && share > 0.0;
        match back {
            Back::Sheet if leaves => self.sheet.update(cx, Sheet::close),
            Back::Sheet => self.sheet.update(cx, |sheet, cx| sheet.lean(share, cx)),
            Back::Install if leaves => self.install.update(cx, InstallSheet::close),
            Back::Install => self.install.update(cx, |install, cx| install.lean(share, cx)),
            Back::Composer if leaves => {
                self.composer.update(cx, |composer, cx| composer.close(window, cx));
                self.playlist_form.update(cx, |form, cx| form.close(window, cx));
                self.tv_form.update(cx, |form, cx| form.close(window, cx));
            }
            Back::Viewer if leaves => self.viewer.update(cx, Viewer::close),
            Back::Composer | Back::Viewer => {}
            Back::Panel => {
                let watch = self.player.read(cx).watch().clone();
                watch.update(cx, |watch, cx| if leaves { watch.go_back(cx) } else { watch.lean_panel(share, cx) });
            }
            Back::FullScreen if leaves => self.player.update(cx, |player, cx| player.set_full(false, cx)),
            Back::Precise if leaves => self.player.update(cx, Player::leave_precise),
            Back::FullScreen | Back::Precise => {}
            Back::Player if leaves => self.player.update(cx, Player::shrink),
            Back::Player if is_over => self.player.update(cx, Player::grow),
            Back::Player => self.player.update(cx, |player, cx| player.lean(share * LEANS, cx)),
            Back::Queue if leaves => self.queue_view.update(cx, QueueView::close),
            Back::Queue => self.queue_view.update(cx, |view, cx| view.lean(share, cx)),
            Back::Remote if leaves => self.remote.update(cx, RemotePlayer::close),
            Back::Remote => self.remote.update(cx, |remote, cx| remote.lean(share, cx)),
            Back::Page => {
                let page = self.pages.top(self.tab).cloned();
                if page.as_ref().is_some_and(|page| page.has_step(cx)) {
                    page.iter().for_each(|page| {
                        if leaves {
                            page.go_back(window, cx);
                        } else {
                            page.lean(share, cx);
                        }
                    });
                } else if leaves {
                    self.close_page(window, cx);
                } else if is_over {
                    self.lean.go(0.0, SHEET, cx);
                } else {
                    self.is_from_right = event.start_position.x > window.viewport_size().width / 2.0;
                    self.lean = Spring::at(if cx.reduce_motion() { 0.0 } else { share });
                }
            }
            Back::Shorts if leaves => {
                self.shorts.update(cx, ShortsPage::go_back);
            }
            Back::Shorts => self.shorts.update(cx, |shorts, cx| shorts.lean(share, cx)),
            Back::Tab if leaves => self.open_tab(Tab::Home, cx),
            Back::Tab => {}
        }
        if is_over {
            self.back = None;
            cx.notify();
        } else {
            window.redraw_view(cx.entity_id());
        }
    }

    fn render_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_dark = self.bar.is_some_and(|bar| bar.is_dark);
        let theme = if is_dark { &self.dark } else { cx.global::<Theme>() };
        let (tabs, creator) = (cx.weak_entity(), cx.weak_entity());
        tab_bar(
            self.tab,
            &self.marks,
            Ground { room: tabs_room(window), is_glass: is_behind_bar(&self.shown()) && !is_large(window) },
            theme,
            cx,
            move |tab, _, cx| {
                let _ = tabs.update(cx, |this, cx| this.open_tab(tab, cx));
            },
            move |_, cx| {
                let _ = creator.update(cx, |this, cx| this.offer_to_create(cx));
            },
        )
        .into_any_element()
    }

    fn view(&self, shown: &Shown) -> AnyElement {
        let style = StyleRefinement::default().size_full();
        match shown {
            Shown::Page(page) => page.view(),
            // It stays as it was drawn while something else moves.
            Shown::Tab(Tab::Home) => self.home.clone().kept(style).into_any_element(),
            Shown::Tab(Tab::Shorts) => self.shorts.clone().kept(style).into_any_element(),
            Shown::Tab(Tab::Subscriptions) => self.subscriptions.clone().kept(style).into_any_element(),
            Shown::Tab(Tab::You) => self.you.clone().kept(style).into_any_element(),
        }
    }

    // The page, with the one that it comes from or goes to while it does.
    fn render_pages(&mut self, window: &Window, cx: &App) -> Div {
        let width = window.viewport_size().width;
        self.turn.take_if(|turn| turn.is_over(cx));
        let layer = |shown: &Shown, by: Move| {
            let below = if is_behind_bar(shown) { px(0.0) } else { bar_height(window) };
            div().absolute().top_0().left_0().right_0().bottom(below).child(moved(self.view(shown), by))
        };
        let now = self.shown();
        let room = div().size_full();
        if let Some(turn) = &self.turn {
            let places = turn.places(width, window);
            let from = places.from.map(|place| layer(&turn.from, place));
            let now = layer(&now, places.to);
            return if places.is_from_above { room.child(now).children(from) } else { room.children(from).child(now) };
        }
        let lean = Lean { share: self.lean.follow(window).clamp(0.0, 1.0), is_from_right: self.is_from_right };
        if lean.share <= 0.0 {
            return room.child(layer(&now, Move::default()));
        }
        let below = self.pages.below(self.tab).map_or(Shown::Tab(self.tab), |page| Shown::Page(page.clone()));
        let untouched = Move { takes_touches: false, ..Move::default() };
        room.child(layer(&below, untouched)).child(layer(&now, lean.place(width)))
    }
}

fn tabs_room(window: &Window) -> Room {
    let safe = window.insets().safe_area;
    if is_large(window) { Room::Beside(safe.left, safe.top) } else { Room::Below(safe.bottom) }
}

fn is_behind_bar(shown: &Shown) -> bool {
    match shown {
        Shown::Tab(tab) => *tab != Tab::Shorts,
        Shown::Page(page) => page.is_behind_bar(),
    }
}

fn share_video(video: &Video, _: &mut App) -> Result<()> {
    share(Some(&video.title), &video.address())
}

fn copy_link(video: &Video, cx: &mut App) -> Result<()> {
    cx.write_to_clipboard(ClipboardItem::new_string(video.address()));
    Ok(())
}

fn open_outside(video: &Video, _: &mut App) -> Result<()> {
    Registry::SYSTEM.open(&Url::parse(&video.address())?, None)
}

// An element's own listener misses the gesture after a key, as the finger counts as gone then.
fn back_area(cx: &Context<Shell>) -> impl IntoElement + use<> {
    let shell = cx.weak_entity();
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            window.on_mouse_event(move |event: &BackGestureEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    let _ = shell.update(cx, |shell, cx| shell.on_back(event, window, cx));
                }
            });
        },
    )
    .absolute()
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Otherwise the system leaves the app. A gesture keeps it on until its end, as Android cancels the gesture as soon as
        // it's off, and a video that leans with the finger doesn't count as whole.
        window.set_back_enabled(self.back.is_some() || self.way_back(cx).is_some());
        let shorts = self.visible_shorts(cx).map(Entity::downgrade);
        if shorts != self.showing {
            cx.defer_in(window, |this, _, cx| this.follow_shorts(cx));
        }
        let are_dark = shorts.is_some() || self.viewer.read(cx).is_open();
        if are_dark != self.has_dark_bars {
            cx.defer_in(window, move |this, _, cx| this.follow_bars(are_dark, cx));
        }
        // On its side, a phone would lay them out for a width that nobody sees them in.
        let is_alone = self.player.read(cx).is_alone(window);
        let pages = (!is_alone).then(|| self.render_pages(window, cx));
        let theme = cx.global::<Theme>().clone();
        // A black theme stays black.
        let is_light = theme.text != self.dark.text;
        let room = tabs_room(window);
        let is_glass = is_behind_bar(&self.shown());
        let bar = Bar { tab: self.tab, is_dark: shorts.is_some() && is_light, is_glass, room };
        let is_same = self.bar.replace(bar) == Some(bar);
        // A screen reader only finds what isn't covered as a whole. What closes is gone for it at once.
        let has_sheet = self.sheet.read(cx).is_open();
        let (has_composer, has_form) = (self.composer.read(cx).is_open(), self.has_form(cx));
        let has_viewer = self.viewer.read(cx).is_open();
        let has_install = self.install.read(cx).is_open();
        let is_form_covered = has_sheet || has_install;
        let is_viewer_covered = is_form_covered || has_composer || has_form;
        let is_player_covered = is_viewer_covered || has_viewer;
        let has_queue = self.queue_view.read(cx).is_open();
        let is_remote_covered = is_player_covered || has_queue || self.player.read(cx).is_whole();
        let is_page_covered = is_remote_covered || self.remote.read(cx).is_open();
        // A video gets its place in the same frame.
        let hides_card = self.hides_updates(cx);
        if hides_card && self.update_card.read(cx).is_shown() {
            cx.defer_in(window, |this, window, cx| {
                this.update_card.update(cx, |update_card, cx| update_card.make_way(window, cx));
            });
        }
        div()
            .relative()
            .size_full()
            .image_cache(self.images.clone())
            .font_family(theme.font.clone())
            .text_size(px(14.0))
            .bg(if is_alone { black(1.0) } else { theme.background.into() })
            .text_color(theme.text)
            .children(
                pages
                    .map(|pages| {
                        let bar = div().absolute().bottom_0().left_0();
                        let bar = match room {
                            Room::Below(_) => bar.w_full().h(bar_height(window)),
                            Room::Beside(left, _) => bar.top_0().w(px(RAIL) + left),
                        };
                        [div().absolute().inset_0().child(pages), bar.child(filled_while(is_same, &self.tab_bar))]
                    })
                    .into_iter()
                    .flatten()
                    .map(|part| unread(part, is_page_covered)),
            )
            .child(unread(self.remote.clone(), is_remote_covered))
            .child(unread(div().absolute().inset_0().child(filled(&self.player)), is_player_covered || has_queue))
            .child(unread(self.queue_view.clone(), is_player_covered || !has_queue))
            .child(unread(self.viewer.clone(), is_viewer_covered || !has_viewer))
            .child(unread(self.composer.clone(), is_form_covered || !has_composer))
            .child(unread(self.playlist_form.clone(), is_form_covered || !has_form))
            .child(unread(self.tv_form.clone(), is_form_covered || !has_form))
            .children((!hides_card).then(|| unread(self.update_card.clone(), is_player_covered || has_queue)))
            .child(self.notice.clone())
            .child(unread(self.install.clone(), has_sheet || !has_install))
            .child(unread(self.sheet.clone(), !has_sheet))
            // Above everything, since the page under the finger has to stay in place during the whole gesture.
            .child(back_area(cx))
    }
}
