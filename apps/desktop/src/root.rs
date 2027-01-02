use std::mem::{replace, take};
use std::path::PathBuf;
use std::time::Duration;

use ferristube_account::Identity;
use ferristube_backend::{Word, word};
use ferristube_extension::Added;
use ferristube_gpui_sys::{
    FloatingPlace, are_animations_on, bring_to_front, float_window, hide_window, is_window_hidden, titlebar,
    watch_display,
};
use ferristube_innertube::{FeedKind, page_link};
use ferristube_log::went_to;
use ferristube_media_sys::Press;
use ferristube_streamer::Cover;
use ferristube_text::account::NOT_DELETED_COMPUTER;
use ferristube_tidy::Part;
use futures::{Stream, StreamExt};
use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, ClickEvent, ClipboardItem, Context, Direction, Div, Entity, FontWeight, Hsla,
    KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, NavigationDirection, Pixels, Point, SharedString,
    Subscription, Task, Window, WindowBackgroundAppearance, WindowHandle, WindowOptions, anchored, deferred, div,
    point, px, size,
};

use crate::account_menu::AccountMenu;
use crate::accounts::{AccountEvent, Accounts, Setup as AccountSetup};
use crate::autoscroll::{Autoscroll, Scroller};
use crate::backend::Backend;
use crate::backup::{Backups, SettingsRestored};
use crate::browser::{Links, Stage, open_in_browser, package_path};
use crate::card_hover::CardHover;
use crate::card_state::Turns;
use crate::channel_page::ChannelView;
use crate::clean_link::clean_link;
use crate::cleanup_page::CleanupPage;
use crate::collaborators::{CollaboratorsDialog, SubscriptionChanged};
use crate::context_menu::{Action, ContextMenu};
use crate::create_menu::create_menu;
use crate::devices::{DeviceBar, Devices, HelpWindow, PairingWindow, TvWindow};
use crate::download_dialog::DownloadDialog;
use crate::download_progress::show_in_taskbar;
use crate::downloads::{DownloadList, ListOrder, Told};
use crate::downloads_button::DownloadsButton;
use crate::downloads_page::DownloadsPage;
use crate::downloads_panel::DownloadsPanel;
use crate::explore_page::ExploreView;
use crate::extensions::{Extensions, hides};
use crate::feed_page::FeedPage;
use crate::feel::{FrameMeter, SavedFeel};
use crate::find::{FindBar, Room as FindRoom, Target};
use crate::focus_scroll::FocusScroll;
use crate::guide::{Guide, page_width};
use crate::images::RecentImages;
use crate::left_off::left_off;
use crate::media_controls::{Key, MediaControls};
use crate::motion::{Entrance, Presence};
use crate::navigation::{PageEvent, Place};
use crate::notifications_panel::{NotificationsPanel, want_comment};
use crate::page_change::PageChange;
use crate::page_menu::PageMenu;
use crate::past_searches::past_searches;
use crate::picture_viewer::PictureViewer;
use crate::player::{
    Look, MiniFrame, PipView, PlayerEvent, PlayerView, Pull, Shape, Zoom, start_video, toggle_theater,
};
use crate::playlist_page::PlaylistPage;
use crate::post_page::PostView;
use crate::preferences::{Changed, Preferences};
use crate::queue::{Queue, Queued, Removed, Spot};
use crate::report_dialog::ReportDialog;
use crate::saved_windows::{PlaceKeeper, keep_pip};
use crate::scroll_place::{ScrollPlace, watch_mouse};
use crate::scrollbar::window_scrollbar;
use crate::search_field::{SearchField, Submitted};
use crate::search_page::SearchPage;
use crate::selection;
use crate::settings::{Folders, Settings};
use crate::settings_page::{OfferExtension, SettingsPage};
use crate::share_dialog::ShareDialog;
use crate::shelf::{AnyShelf, make_room};
use crate::shortcuts::Shortcut;
use crate::shorts_page::{ShortChanged, ShortsPage};
use crate::streamer::{Streamer, YOU, cover_panel, covers, without_handles};
use crate::theme::{Theme, black};
use crate::top_bar::{AccountState, TopBar, top_bar};
use crate::updates::{CARD_WIDTH, UpdateCard, Updates, must_hide};
use crate::user_extensions::{ExtensionDeed, InstallDialog, UserExtensionEvent, UserExtensions};
use crate::voice_search::{VoiceDialog, VoiceEvent};
use crate::watch_page::{Beside, Room, SaveMenu, TOP_BAR, WatchPage};
use crate::way::{PageTitle, Toward, Visit, Way, WayEvent};
use crate::why_dialog::WhyDialog;

const NOTICE_TIME: Duration = Duration::from_secs(4);
// Around the miniplayer, and between it and the queue.
const MINI_MARGIN: f32 = 16.0;
const QUEUE_GAP: f32 = 8.0;
const QUEUE_BAR: f32 = 52.0;
// How far a notice is from the bottom, also while a video fills the display.
const NOTICE_BOTTOM: f32 = 16.0;
const ABOVE_CONTROLS: f32 = 88.0;
const NOTICE_RISE: f32 = 8.0;
const SAVE_MENU_MARGIN: f32 = 8.0;

pub struct Root {
    backend: Backend,
    player: Entity<PlayerView>,
    guide: Entity<Guide>,
    feed: Entity<FeedPage>,
    channel: Entity<ChannelView>,
    explore: Entity<ExploreView>,
    playlist: Entity<PlaylistPage>,
    cleanup: Entity<CleanupPage>,
    settings: Entity<SettingsPage>,
    downloads: Entity<DownloadsPage>,
    downloads_button: Entity<DownloadsButton>,
    downloads_panel: Entity<DownloadsPanel>,
    download_dialog: Entity<DownloadDialog>,
    voice: Entity<VoiceDialog>,
    // What was stopped for the microphone, and goes on afterwards.
    paused_for_voice: Option<Paused>,
    page: Entity<WatchPage>,
    shorts: Entity<ShortsPage>,
    queue: Entity<Queue>,
    search: Entity<SearchPage>,
    field: Entity<SearchField>,
    find: Entity<FindBar>,
    accounts: Entity<Accounts>,
    account_menu: Entity<AccountMenu>,
    notifications: Entity<NotificationsPanel>,
    create: Entity<PageMenu>,
    collaborators: Entity<CollaboratorsDialog>,
    hover: Entity<CardHover>,
    pub why: Entity<WhyDialog>,
    pub report: Entity<ReportDialog>,
    // While YouTube is asked which video it's from.
    pub clip_load: Option<Task<()>>,
    install: Entity<InstallDialog>,
    pictures: Entity<PictureViewer>,
    post: Entity<PostView>,
    images: Entity<RecentImages>,
    place: Place,
    // The person wants to see this page though Streamer mode covers it.
    is_uncovered: bool,
    // Nothing until that is known.
    was_streaming: Option<bool>,
    // The video that goes on in the corner while another page is open, or in a window of its own.
    mini: Option<Place>,
    mini_frame: MiniFrame,
    pip: Option<WindowHandle<PipView>>,
    pip_load: Option<Task<()>>,
    way: Entity<Way>,
    // Tells pages apart, so that what was selected on one doesn't stay for the next.
    page_count: usize,
    // The page that opens now is one that the person has been on.
    is_returning: bool,
    // Where the page goes once it has loaded again.
    returning: Option<ScrollPlace>,
    change: PageChange,
    // Of the video in the corner, if it wasn't on screen before.
    mini_entrance: Entrance,
    autoscroll: Option<Autoscroll>,
    focus_scroll: FocusScroll,
    context_menu: Option<ContextMenu>,
    save: Entity<SaveMenu>,
    save_position: Point<Pixels>,
    share: Entity<ShareDialog>,
    window: AnyWindowHandle,
    // Whether the last right-click was on selected text.
    is_on_selection: bool,
    // The last one, also once it's gone.
    notice: SharedString,
    notice_look: Presence,
    // The notice is about what the queue can put back.
    has_undo: bool,
    notice_timer: Option<Task<()>>,
    // Nobody who asks for another page has the window at hand.
    leaves_full_screen: bool,
    is_seen_through: bool,
    // Ends with the window, so that a link which comes too late starts the program again.
    links: Option<Task<()>>,
    pairing: Entity<PairingWindow>,
    help: Entity<HelpWindow>,
    tv_window: Entity<TvWindow>,
    device_bar: Entity<DeviceBar>,
    update_card: Entity<UpdateCard>,
    has_update: bool,
    media: Entity<MediaControls>,
    // Before another device asked for the video.
    pub was_playing: bool,
    _device_subscriptions: [Subscription; 6],
    _subscriptions: [Subscription; 51],
}

// Where the video plays in this window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stand {
    Nowhere,
    Page,
    Corner,
}

#[derive(Clone, Copy)]
enum Paused {
    Video,
    Short,
}

impl Root {
    pub fn new(first: Option<Place>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::follow_see_through(window, cx);
        watch_display(window, cx);
        let backend = cx.global::<Backend>().clone();
        let player = cx.new(PlayerView::new);
        let extensions = UserExtensions::of(cx);
        extensions.update(cx, |extensions, cx| extensions.follow(&player, cx));
        let queue = cx.new(Queue::new);
        let page = cx.new(|cx| WatchPage::new(player.clone(), queue.clone(), cx));
        let shorts = cx.new(|cx| ShortsPage::new(player.clone(), cx));
        let field = cx.new(|cx| SearchField::new("Search or paste a link", cx));
        let search = cx.new(SearchPage::new);
        let guide = cx.new(Guide::new);
        let feed = cx.new(FeedPage::new);
        let channel = cx.new(ChannelView::new);
        let explore = cx.new(|cx| ExploreView::new(cx));
        let playlist = cx.new(PlaylistPage::new);
        let cleanup = cx.new(CleanupPage::new);
        let settings = cx.new(SettingsPage::new);
        let downloads = cx.new(DownloadsPage::new);
        let downloads_panel = cx.new(DownloadsPanel::new);
        let downloads_button = cx.new(|cx| DownloadsButton::new(downloads_panel.clone(), cx));
        let download_dialog = cx.new(DownloadDialog::new);
        let voice = cx.new(|cx| VoiceDialog::new(window, cx));
        let download_list = DownloadList::of(cx);
        show_in_taskbar(window, cx);
        let setup = AccountSetup {
            profile: cx.global::<Folders>().sign_in.clone(),
            not_deleted: NOT_DELETED_COMPUTER,
            on_arrange: Streamer::learn,
        };
        let accounts = cx.new(|cx| Accounts::new(setup, cx));
        let account_menu = cx.new(|cx| AccountMenu::new(accounts.clone(), cx));
        let notifications = cx.new(|cx| NotificationsPanel::new(window, cx));
        let hover = CardHover::start(player.clone(), queue.clone(), window, cx);
        let why = cx.new(WhyDialog::new);
        let report = cx.new(ReportDialog::new);
        let install = cx.new(InstallDialog::new);
        let post = cx.new(PostView::new);
        let root = cx.weak_entity();
        let collaborators = cx.new(CollaboratorsDialog::new);
        let (save, share) = (cx.new(SaveMenu::new), cx.new(ShareDialog::new));
        let way = cx.new(Way::new);
        let subscriptions = [
            cx.subscribe(&way, |this, _, event, cx| match event {
                WayEvent::Walk(toward, steps) => this.walk(*toward, *steps, cx),
                WayEvent::Reload => this.reload_page(cx),
            }),
            cx.subscribe(&save, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.observe(&save, |_, _, cx| cx.notify()),
            cx.subscribe(&share, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&collaborators, |this, _, event: &PageEvent, cx| this.on_page_event(event, cx)),
            cx.subscribe(&collaborators, |this, _, event: &SubscriptionChanged, cx| {
                this.page.update(cx, |page, cx| page.on_subscription(event, cx));
            }),
            cx.intercept_keystrokes(move |event, window, cx| selection::on_key(&root, event, window, cx)),
            cx.subscribe(&notifications, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.observe(&notifications, |_, _, cx| cx.notify()),
            cx.subscribe(&hover, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&why, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&post, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.observe_in(&post, window, |this, _, window, cx| this.show_title(window, cx)),
            cx.subscribe_in(&player, window, |this, _, event, window, cx| match event {
                PlayerEvent::Notice(text) => this.show_notice(text.clone(), cx),
                PlayerEvent::TheaterToggled => {
                    toggle_theater(cx);
                    cx.notify();
                }
                PlayerEvent::Ended => this.page.update(cx, |page, cx| page.on_ended(cx)),
                PlayerEvent::Replayed => this.page.update(cx, |page, cx| page.cancel_up_next(cx)),
                PlayerEvent::Next => this.play_neighbour(true, cx),
                PlayerEvent::Previous => this.play_neighbour(false, cx),
                PlayerEvent::Devices(pick) => this.pick_device(*pick, cx),
                PlayerEvent::Loaded => this.queue.update(cx, |queue, _| queue.on_loaded()),
                PlayerEvent::Refused => this.skip_refused(cx),
                PlayerEvent::PassedOver => this.pass_over(cx),
                PlayerEvent::Instead(video_id) => this.replace_video(Place::video(video_id.clone()), cx),
                PlayerEvent::FocusSearch => this.focus_search(window, cx),
                PlayerEvent::SignIn => {
                    this.leave_pip(window, cx);
                    this.account_menu.update(cx, |menu, cx| menu.sign_in(cx));
                    if window.is_fullscreen() {
                        window.toggle_fullscreen();
                    }
                }
                PlayerEvent::Miniplayer => this.open_mini(window, cx),
                PlayerEvent::PictureInPicture => this.open_pip(window, cx),
                PlayerEvent::Expand if this.pip.is_some() => this.leave_pip(window, cx),
                PlayerEvent::Expand => {
                    if let Some(place) = this.mini.clone() {
                        this.go(place, cx);
                    }
                }
                PlayerEvent::Close if this.pip.is_some() => {
                    this.player.update(cx, |player, cx| player.pause(cx));
                    this.close_pip(cx);
                }
                PlayerEvent::Close => this.close_mini(cx),
            }),
            cx.subscribe(&page, |this, _, event, cx| match event {
                // The next video, because nothing else of the page is on screen then.
                PageEvent::Go(place) if this.mini.is_some() => this.play(place.clone(), cx),
                _ => this.on_page_event(event, cx),
            }),
            cx.subscribe(&queue, |this, _, Removed(text), cx| {
                this.show_notice((*text).into(), cx);
                this.has_undo = true;
            }),
            cx.subscribe(&guide, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&shorts, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&feed, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&channel, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&explore, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&playlist, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&cleanup, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&settings, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&search, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&downloads, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&downloads_panel, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe(&download_dialog, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.subscribe_in(&voice, window, |this, _, event, window, cx| this.on_voice(event, window, cx)),
            cx.subscribe(&download_list, |this, _, Told(text), cx| this.show_notice(text.clone(), cx)),
            cx.subscribe(&extensions, |this, _, event, cx| {
                if let UserExtensionEvent::Notice(text) = event {
                    this.show_notice(text.clone(), cx);
                }
            }),
            cx.subscribe_in(&settings, window, |this, _, OfferExtension(path), window, cx| {
                this.offer_extension(path.clone(), window, cx);
            }),
            // The menu of a video says how far its download is.
            cx.observe(&download_list, |this, _, cx| {
                if this.context_menu.as_ref().is_some_and(ContextMenu::is_open) {
                    cx.notify();
                }
            }),
            cx.subscribe(&account_menu, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.observe(&accounts, |_, _, cx| cx.notify()),
            cx.subscribe(&accounts, |this, _, event, cx| match event {
                AccountEvent::Notice(text) => this.show_notice(text.clone(), cx),
                AccountEvent::SignIn => {}
                AccountEvent::Changed { was_signed_out } => {
                    left_off(cx).follow_account(&this.backend);
                    past_searches(cx).follow_account(&this.backend);
                    this.refresh(cx);
                    // It may have been waiting for a sign-in.
                    let is_saved = this.player.read(cx).offline().is_some_and(|offline| !offline.is_instead);
                    if *was_signed_out && this.has_video() && !is_saved {
                        this.player.update(cx, |player, cx| player.retry(cx));
                    }
                }
            }),
            cx.observe(&Updates::of(cx), |this, updates, cx| {
                let has_update = updates.read(cx).has_news();
                if replace(&mut this.has_update, has_update) != has_update {
                    cx.notify();
                }
            }),
            cx.subscribe(&Preferences::of(cx), |this, _, change, cx| this.reload(*change, cx)),
            cx.subscribe(&Backups::of(cx), |this, _, _: &SettingsRestored, cx| {
                this.player.update(cx, |player, cx| player.follow_settings(cx));
            }),
            cx.subscribe_in(&field, window, |this, _, Submitted(text), window, cx| {
                let text = text.trim();
                let place = match page_link(text) {
                    Some(link) => link.into(),
                    None if text.is_empty() => return,
                    None => Place::Search(text.to_owned()),
                };
                window.focus(&this.player.read(cx).focus.clone(), cx);
                this.go(place, cx);
            }),
            cx.observe_in(&page, window, |this, _, window, cx| {
                this.show_title(window, cx);
                if this.mini.is_some() {
                    cx.notify();
                }
            }),
            cx.observe_in(&shorts, window, |this, shorts, window, cx| this.follow_shorts(&shorts, window, cx)),
            cx.observe_in(&feed, window, |this, _, window, cx| this.show_title(window, cx)),
            cx.observe_in(&channel, window, |this, _, window, cx| this.show_title(window, cx)),
            cx.observe_in(&explore, window, |this, _, window, cx| this.show_title(window, cx)),
            cx.observe_in(&playlist, window, |this, _, window, cx| this.show_title(window, cx)),
            // What had it is gone, and the player's keys only work with it.
            cx.on_focus_lost(window, |this, window, cx| window.focus(&this.player.read(cx).focus.clone(), cx)),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    return this.stop_autoscroll(cx);
                }
                // It may have been changed in Windows' settings meanwhile.
                cx.set_reduce_motion(!are_animations_on());
                if this.place == Place::Settings || cx.global::<Links>().stage(cx) == Stage::TurningOff {
                    // The user may come back from Windows' settings.
                    Links::refresh(cx);
                }
            }),
            cx.observe_global_in::<Streamer>(window, Self::follow_streamer),
            cx.observe_global_in::<Settings>(window, |_, window, cx| Self::follow_see_through(window, cx)),
            cx.observe_window_appearance(window, |_, window, cx| {
                cx.set_global(Theme::chosen(cx.global::<Settings>().appearance, window.appearance(), cx));
                cx.refresh_windows();
            }),
        ];
        let pairing = cx.new(PairingWindow::new);
        let help = cx.new(HelpWindow::new);
        let tv_window = cx.new(|cx| TvWindow::new(window, cx));
        let device_bar = cx.new(DeviceBar::new);
        let device_subscriptions = [
            cx.subscribe_in(&Devices::of(cx), window, |this, _, event, window, cx| {
                this.on_device_event(event, window, cx);
            }),
            cx.observe(&Devices::of(cx), |this, _, cx| {
                this.share_playback(cx);
                this.share_queue(cx);
                cx.notify();
            }),
            cx.subscribe(&pairing, |this, _, event, cx| this.on_page_event(event, cx)),
            cx.observe(&player, |this, _, cx| this.share_playback(cx)),
            cx.observe(&queue, |this, _, cx| this.share_queue(cx)),
            cx.subscribe(&shorts, |this, _, _: &ShortChanged, cx| this.share_playback(cx)),
        ];
        let focus = player.read(cx).focus.clone();
        window.focus(&focus, cx);
        let root = cx.weak_entity();
        let sources = (player.clone(), page.clone(), shorts.clone());
        let media = cx.new(|cx| MediaControls::new(root, sources, window, cx));
        let root = cx.weak_entity();
        let update_card = cx.new(|cx| UpdateCard::new(root, window, cx));

        let mut this = Self {
            backend,
            player,
            guide,
            feed,
            channel,
            explore,
            playlist,
            cleanup,
            settings,
            downloads,
            downloads_button,
            downloads_panel,
            download_dialog,
            voice,
            paused_for_voice: None,
            page,
            shorts,
            queue,
            search,
            field,
            find: cx.new(FindBar::new),
            accounts,
            account_menu,
            notifications,
            create: cx.new(PageMenu::new),
            collaborators,
            hover,
            why,
            report,
            clip_load: None,
            install,
            pictures: cx.new(PictureViewer::new),
            post,
            images: cx.new(|_| RecentImages::default()),
            place: Place::HOME,
            is_uncovered: false,
            was_streaming: Some(cx.global::<Streamer>()).filter(|it| it.is_settled()).map(Streamer::is_on),
            mini: None,
            mini_frame: MiniFrame::default(),
            pip: None,
            pip_load: None,
            way,
            page_count: 0,
            is_returning: false,
            returning: None,
            change: PageChange::default(),
            mini_entrance: Entrance::default(),
            autoscroll: None,
            focus_scroll: FocusScroll::default(),
            context_menu: None,
            save,
            save_position: Point::default(),
            share,
            window: window.window_handle(),
            is_on_selection: false,
            notice: SharedString::default(),
            notice_look: Presence::hidden(),
            has_undo: false,
            notice_timer: None,
            leaves_full_screen: false,
            is_seen_through: false,
            links: None,
            pairing,
            help,
            tv_window,
            device_bar,
            update_card,
            has_update: false,
            media,
            was_playing: false,
            _device_subscriptions: device_subscriptions,
            _subscriptions: subscriptions,
        };
        let is_signed_in = this.backend.youtube.account().is_signed_in();
        let first = first.unwrap_or_else(|| cx.global::<Settings>().start_page.place(is_signed_in));
        this.show(first, cx);
        this
    }

    fn on_page_event(&mut self, event: &PageEvent, cx: &mut Context<Self>) {
        match event {
            PageEvent::Go(place) => self.go(place.clone(), cx),
            PageEvent::Notice(text) => self.show_notice(text.clone(), cx),
            PageEvent::Menu(menu) => {
                let menu = menu.clone().with_devices(Devices::of(cx).read(cx).connected(cx));
                self.context_menu = Some(if self.is_on_selection { menu.with_selection() } else { menu });
                cx.notify();
            }
            PageEvent::Act(action) => self.act(action.clone(), cx),
            PageEvent::Download(order) => self.download(order.clone(), cx),
            PageEvent::Collaborators(all) => {
                self.collaborators.update(cx, |dialog, cx| dialog.open(all.clone(), cx));
            }
            PageEvent::SignIn => {
                self.account_menu.update(cx, |menu, cx| menu.sign_in(cx));
            }
        }
    }

    fn on_voice(&mut self, event: &VoiceEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            VoiceEvent::Listening => {
                self.page.update(cx, |page, cx| page.cancel_up_next(cx));
                if self.shorts.read(cx).is_playing(cx) {
                    self.shorts.update(cx, ShortsPage::pause);
                    self.paused_for_voice = Some(Paused::Short);
                } else if self.player.read(cx).is_open() && self.player.read(cx).is_playing() {
                    self.player.update(cx, |player, cx| player.pause(cx));
                    self.paused_for_voice = Some(Paused::Video);
                }
            }
            VoiceEvent::Closed => match self.paused_for_voice.take() {
                Some(Paused::Short) => self.shorts.update(cx, ShortsPage::resume),
                Some(Paused::Video) => self.player.update(cx, |player, cx| player.resume(cx)),
                None => {}
            },
            VoiceEvent::Search(words) => {
                window.focus(&self.player.read(cx).focus.clone(), cx);
                self.go(Place::Search(words.clone()), cx);
            }
            VoiceEvent::ChooseLanguage => {
                self.go(Place::Settings, cx);
                self.settings.update(cx, |settings, cx| settings.show_setting("voice-language", window, cx));
            }
        }
    }

    fn open_voice(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.voice.update(cx, |voice, cx| voice.open(window, cx));
    }

    // What is on the list already is shown there.
    fn download(&mut self, order: ListOrder, cx: &mut Context<Self>) {
        match &order {
            ListOrder::Video(video) if !DownloadList::of(cx).read(cx).can_order(&video.video_id) => {
                let (this, window, id) = (cx.weak_entity(), self.window, video.video_id.clone());
                cx.defer(move |cx| {
                    let _ = window
                        .update(cx, |_, window, cx| this.update(cx, |this, cx| this.show_download(&id, window, cx)));
                });
            }
            _ => self.download_dialog.update(cx, |dialog, cx| dialog.open(order, cx)),
        }
    }

    // Below the button in the top bar, or on the page if that button isn't there or it's an older one.
    fn show_download(&mut self, video_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let has_button = !hides(Part::DownloadsButton, cx) && !self.is_bare(window, cx);
        let is_shown = has_button
            && video_id.parse().is_ok_and(|id| self.downloads_panel.update(cx, |panel, cx| panel.show(id, window, cx)));
        if !is_shown {
            self.go(Place::Downloads, cx);
        }
    }

    // Whether the video fills the whole window, without the top bar.
    fn is_bare(&self, window: &Window, cx: &App) -> bool {
        let is_short = matches!(self.place, Place::Short(_));
        (window.is_fullscreen() && (is_short || self.place.has_player()))
            || (is_short && self.shorts.read(cx).is_in_mode())
    }

    // Shows the links that come from other programs.
    pub fn listen(
        &mut self,
        mut links: impl Stream<Item = String> + Unpin + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.links = Some(cx.spawn_in(window, async move |this, cx| {
            while let Some(link) = links.next().await {
                let _ = this.update_in(cx, |this, window, cx| this.open_link(&link, window, cx));
            }
        }));
    }

    // Without a link, the program was only started again.
    fn open_link(&mut self, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(package) = package_path(link) {
            bring_to_front(window, cx);
            return self.offer_extension(package, window, cx);
        }
        let place = Place::at(link);
        if place.is_none() && !link.is_empty() {
            return;
        }
        bring_to_front(window, cx);
        if let Some(place) = place {
            self.go(place, cx);
        }
    }

    // Only shows what is in the file. Installing it takes a yes.
    pub fn offer_extension(&mut self, package: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.install.update(cx, |install, cx| install.open(package, window, cx));
        cx.notify();
    }

    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.context_menu {
            menu.close();
            cx.notify();
        }
    }

    pub fn is_menu_open(&self) -> bool {
        self.context_menu.as_ref().is_some_and(ContextMenu::is_open)
    }

    pub fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        match action {
            Action::Go(place) => self.go(place, cx),
            Action::OpenInBrowser(url) => open_in_browser(&url, cx),
            Action::Card(card, deed) => self.act_on_card(&card, deed, cx),
            Action::Post(post, deed) => self.act_on_post(&post, deed, cx),
            Action::ShowPictures(pictures, first) => {
                self.pictures.update(cx, |viewer, cx| viewer.open(pictures, first, cx));
            }
            Action::Report(form) => self.report(form, cx),
            Action::Share(shared) => {
                let (window, share) = (self.window, self.share.clone());
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        share.update(cx, |share, cx| share.open(shared, window, cx));
                    });
                });
            }
            Action::Extension(id, ExtensionDeed::Settings) => {
                self.settings.update(cx, |settings, cx| settings.show_extension(&id, cx));
                self.go(Place::Settings, cx);
            }
            Action::Extension(id, deed) => {
                UserExtensions::of(cx).update(cx, |extensions, cx| extensions.carry_out(&id, deed, cx));
            }
            Action::Copy { text, notice } => {
                let text = if cx.global::<Settings>().clean_links { clean_link(&text).into_owned() } else { text };
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.show_notice(notice.into(), cx);
            }
            Action::CopySelection => {
                let window = self.window;
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| selection::copy(window, cx));
                });
            }
            Action::Download(order) => self.download(ListOrder::Video(order), cx),
            Action::Queue(video, spot) => self.add_to_queue(video, spot, cx),
            Action::PlayAll(videos) => {
                let Some(first) = videos.first() else { return };
                self.queue.update(cx, |queue, cx| queue.play_all(&videos, cx));
                self.go(Place::video(first.video_id.to_string()), cx);
            }
            Action::PlayOn(device, video) => {
                Devices::of(cx).update(cx, |devices, cx| devices.play_on(device, video, cx));
            }
            Action::QueueOn(device, video) => {
                Devices::of(cx).update(cx, |devices, cx| devices.queue_on(device, video, cx));
            }
            Action::Unqueue(video_id) => self.queue.update(cx, |queue, cx| queue.remove(&video_id, cx)),
            Action::HideChannel { id, name } => {
                let notice = match Extensions::hide_channel(&id, &name, cx) {
                    Added::IsFull => {
                        "Your list of hidden channels is full. Remove one in Settings, under Tidy up.".into()
                    }
                    _ => format!("Videos from {name} are now hidden. You can undo this in Settings, under Tidy up."),
                };
                self.show_notice(notice.into(), cx);
            }
            Action::SaveToPlaylist(..) if self.identity().is_none() => {
                self.show_notice(word(Word::SignInToSave, cx), cx);
            }
            Action::SaveToPlaylist(video_id, position) => {
                self.save_position = position;
                self.save.update(cx, |save, cx| save.open(video_id, cx));
            }
            Action::SaveToWatchLater(video_id) => {
                self.save_for_later(video_id.into(), true, Turns::default().take(), cx, |this, is_done, cx| {
                    if is_done {
                        this.show_notice("Saved to Watch later".into(), cx);
                    }
                });
            }
        }
    }

    pub fn backend(&self) -> &Backend {
        &self.backend
    }

    pub fn identity(&self) -> Option<Identity> {
        self.backend.youtube.account().identity()
    }

    pub fn queue(&self) -> &Entity<Queue> {
        &self.queue
    }

    pub fn player(&self) -> &Entity<PlayerView> {
        &self.player
    }

    pub fn page(&self) -> &Entity<WatchPage> {
        &self.page
    }

    pub fn shorts(&self) -> &Entity<ShortsPage> {
        &self.shorts
    }

    pub fn pairing(&self) -> &Entity<PairingWindow> {
        &self.pairing
    }

    pub fn help(&self) -> &Entity<HelpWindow> {
        &self.help
    }

    pub fn tv_window(&self) -> &Entity<TvWindow> {
        &self.tv_window
    }

    pub fn place(&self) -> &Place {
        &self.place
    }

    pub fn cancel_up_next(&self, cx: &mut Context<Self>) {
        self.page.update(cx, |page, cx| page.cancel_up_next(cx));
    }

    // Where the video is now, big or small, or on its page.
    pub fn open_here(&mut self, place: Place, cx: &mut Context<Self>) {
        if self.mini.is_some() {
            self.play(place, cx);
        } else {
            self.go(place, cx);
        }
    }

    pub fn show_hidden_window(&self, window: &Window, cx: &App) {
        if is_window_hidden(window) {
            bring_to_front(window, cx);
        }
    }

    pub fn play_neighbour(&mut self, is_next: bool, cx: &mut Context<Self>) {
        let page = self.page.read(cx);
        let place = if is_next { page.next_place(cx) } else { page.previous_place(cx) };
        match place {
            Some(place) if is_next => self.play_next(place, true, cx),
            Some(place) => self.play(place, cx),
            None => {}
        }
    }

    // In the corner, or in a window of its own.
    pub fn has_small_player(&self) -> bool {
        self.mini.is_some() || self.pip.is_some() || self.pip_load.is_some()
    }

    // Besides the dialogs, which cover the whole window.
    pub fn has_open_panel(&self, cx: &App) -> bool {
        self.account_menu.read(cx).is_open()
            || self.notifications.read(cx).is_open()
            || self.downloads_panel.read(cx).is_open()
            || self.create.read(cx).is_shown()
            || self.way.read(cx).is_menu_open(cx)
            || self.save.read(cx).is_open()
    }

    pub fn is_at_about(&self, cx: &App) -> bool {
        self.place == Place::Settings && self.settings.read(cx).is_at_about()
    }

    pub fn has_video(&self) -> bool {
        self.mini.is_some() || self.place.has_player()
    }

    pub fn add_to_queue(&mut self, video: Queued, spot: Spot, cx: &mut Context<Self>) {
        let playing = self.has_video().then(|| self.page.read(cx).playing(cx));
        let notice = self.queue.update(cx, |queue, cx| queue.add(video, spot, playing, cx));
        self.show_notice(notice, cx);
        if !self.has_video() {
            self.start_queue(cx);
            return;
        }
        // The queue was over, and there is nothing to interrupt.
        let is_waiting = self.mini.is_some() && self.player.read(cx).has_ended();
        if is_waiting || self.page.read(cx).is_counting_down(cx) {
            self.page.update(cx, |page, cx| {
                page.cancel_up_next(cx);
                page.on_ended(cx);
            });
        }
    }

    // Plays it in the corner, so that the page stays.
    fn start_queue(&mut self, cx: &mut Context<Self>) {
        // It would play over the Short.
        if matches!(self.place, Place::Short(_)) {
            return;
        }
        if let Some(place) = self.queue.read(cx).next_place() {
            self.mini = Some(place.clone());
            self.shape_player(cx);
            self.play(place, cx);
        }
    }

    fn undo_removal(&mut self, cx: &mut Context<Self>) {
        self.notice_look.set(false);
        let playing = self.has_video().then(|| self.page.read(cx).playing(cx).video_id);
        self.queue.update(cx, |queue, cx| queue.undo(playing.as_deref(), cx));
        if playing.is_none() {
            self.start_queue(cx);
        }
        cx.notify();
    }

    fn skip_refused(&mut self, cx: &mut Context<Self>) {
        if let Some((title, place)) = self.queue.update(cx, Queue::on_refused) {
            self.show_notice(format!("Skipped a video that can't be played: {title}").into(), cx);
            let is_called = self.player.read(cx).is_next_called();
            self.play_next(place, is_called, cx);
        }
    }

    // As if the video hadn't been there. If nothing follows it, it plays.
    fn pass_over(&mut self, cx: &mut Context<Self>) {
        let page = self.page.read(cx);
        let open = page.video_id();
        let is_open = |place: &Place| matches!(place, Place::Video { video_id, .. } if *video_id == *open);
        let next = if self.player.read(cx).is_next_called() { page.next_place(cx) } else { page.next_by_itself(cx) };
        match next.filter(|place| !is_open(place)) {
            Some(place) => self.play_instead(place, cx),
            None => self.player.update(cx, PlayerView::play_held),
        }
    }

    // What would have followed the other video follows this one.
    fn replace_video(&mut self, place: Place, cx: &mut Context<Self>) {
        self.queue.update(cx, |queue, _| queue.on_replaced(&place));
        self.play_instead(place, cx);
    }

    // Takes the place of the video that was about to play, also in the history of pages.
    fn play_instead(&mut self, place: Place, cx: &mut Context<Self>) {
        self.player.update(cx, |player, _| player.expect(&place, player.is_next_called()));
        if self.mini.is_some() {
            self.play(place, cx);
        } else {
            self.show(place.preferred(cx), cx);
        }
    }

    // It comes by itself, or after a press on "Next", and nobody has picked this very video.
    fn play_next(&mut self, place: Place, is_called: bool, cx: &mut Context<Self>) {
        self.player.update(cx, |player, _| player.expect(&place, is_called));
        self.play(place, cx);
    }

    // Goes before every video that opens.
    fn tell_queue(&self, place: &Place, cx: &mut Context<Self>) {
        let resume = self.page.read(cx).next_in_playlist(cx);
        self.queue.update(cx, |queue, cx| queue.on_open(place, resume, cx));
    }

    pub fn go(&mut self, place: Place, cx: &mut Context<Self>) {
        let place = place.preferred(cx);
        if let Place::Clip(id) = place {
            return self.open_clip(id, cx);
        }
        self.clip_load = None;
        if let Place::Search(query) = &place {
            past_searches(cx).add(query, &self.backend);
        }
        if self.place != place {
            let visit = self.visit(cx);
            self.way.update(cx, |way, cx| way.leave(visit, cx));
        }
        self.leave_full_screen_for(&place);
        self.show(place, cx);
    }

    fn visit(&self, cx: &App) -> Visit {
        let scroll = self.returning.or_else(|| ScrollPlace::of(&self.scroller(cx)?));
        Visit { place: self.place.clone(), scroll, title: self.page_title(cx) }
    }

    fn walk(&mut self, toward: Toward, steps: usize, cx: &mut Context<Self>) {
        let now = self.visit(cx);
        if let Some(visit) = self.way.update(cx, |way, cx| way.walk(toward, steps, now, cx)) {
            self.leave_full_screen_for(&visit.place);
            self.return_to(visit, cx);
        }
    }

    // Loads the open page again, from its top. A video goes on playing.
    fn reload_page(&mut self, cx: &mut Context<Self>) {
        self.returning = None;
        self.close_context_menu(cx);
        self.save.update(cx, SaveMenu::close);
        self.hover.update(cx, CardHover::leave);
        match self.place.clone() {
            Place::Settings | Place::Downloads | Place::Saved(_) | Place::Clip(_) => {}
            Place::Feed(kind) => self.feed.update(cx, |feed, cx| {
                feed.forget(cx);
                feed.open(kind, cx);
            }),
            Place::Channel { id, tab } => self.channel.update(cx, |channel, cx| {
                channel.forget();
                channel.open(id, tab, cx);
            }),
            Place::ChannelSearch { id, query } => self.channel.update(cx, |channel, cx| {
                channel.forget();
                channel.search(id, query, cx);
            }),
            Place::Post(link) => self.post.update(cx, |post, cx| {
                post.forget(cx);
                post.open(link, cx);
            }),
            Place::Explore(page) => self.explore.update(cx, |explore, cx| {
                explore.forget();
                explore.open(&page, cx);
            }),
            Place::Playlist(id) => self.playlist.update(cx, |playlist, cx| {
                playlist.drop_page(cx);
                playlist.open(id, cx);
            }),
            Place::Cleanup(_) => self.cleanup.update(cx, CleanupPage::reload),
            Place::Short(link) => self.shorts.update(cx, |shorts, cx| {
                shorts.forget(cx);
                shorts.open(link, cx);
            }),
            Place::Video { video_id, playlist, .. } => {
                self.page.update(cx, |page, cx| page.open(video_id, playlist, cx));
                if self.player.read(cx).has_failed() {
                    self.player.update(cx, |player, cx| player.retry(cx));
                }
            }
            Place::Search(query) => self.search.update(cx, |search, cx| {
                search.forget();
                search.open(query, cx);
            }),
        }
        cx.notify();
    }

    fn return_to(&mut self, visit: Visit, cx: &mut Context<Self>) {
        self.is_returning = true;
        self.show(visit.place, cx);
        self.is_returning = false;
        // Most pages still have what they had loaded, but somebody can have scrolled there since.
        self.returning = visit.scroll;
        if visit.scroll.is_none()
            && let Some(scroller) = self.scroller(cx)
        {
            ScrollPlace::go_to_top(&scroller);
        }
    }

    // Only videos fill the display.
    fn leave_full_screen_for(&mut self, place: &Place) {
        self.leaves_full_screen = !place.has_player() && !matches!(place, Place::Short(_));
    }

    fn go_home(&mut self, cx: &mut Context<Self>) {
        self.feed.update(cx, |feed, _| feed.forget_home());
        self.go(Place::HOME, cx);
    }

    // The page goes from one Short to the next by itself, and Back leads to the last one.
    fn follow_shorts(&mut self, shorts: &Entity<ShortsPage>, window: &mut Window, cx: &mut Context<Self>) {
        let Place::Short(shown) = &mut self.place else { return };
        let link = shorts.read(cx).link();
        if link.is_some() && link != shown.as_ref() {
            *shown = link.cloned();
        }
        self.show_title(window, cx);
    }

    fn show(&mut self, place: Place, cx: &mut Context<Self>) {
        let was = self.stand();
        let has_same_frame = self.place.is_like(&place)
            || match &place {
                Place::Channel { id, .. } | Place::ChannelSearch { id, .. } => {
                    matches!(self.place, Place::Channel { .. } | Place::ChannelSearch { .. })
                        && self.channel.read(cx).is_at(id)
                }
                Place::Explore(page) => {
                    matches!(self.place, Place::Explore(_)) && self.explore.read(cx).has_tab(page, cx)
                }
                _ => false,
            };
        let picture = match &place {
            Place::Video { video_id, .. } if self.place != place => self.hover.read(cx).card_picture(video_id, cx),
            _ => None,
        };
        let is_playing_it = matches!(
            (&self.mini, &place),
            (Some(Place::Video { video_id: playing, .. }), Place::Video { video_id, .. }) if playing == video_id
        );
        self.returning = None;
        self.autoscroll = None;
        self.is_uncovered &= self.place == place;
        self.page_count += usize::from(self.place != place);
        self.close_context_menu(cx);
        self.save.update(cx, SaveMenu::close);
        self.hover.update(cx, CardHover::leave);
        if matches!(place, Place::Short(_)) {
            // It would play over the Short.
            self.close_pip(cx);
            self.mini = None;
            self.shape_player(cx);
        } else {
            self.shorts.update(cx, |shorts, cx| shorts.leave(cx));
            self.keep_playing(&place, cx);
        }
        if !place.has_player() {
            self.page.update(cx, WatchPage::cover_again);
        }
        match &place {
            Place::Settings => Links::refresh(cx),
            Place::Downloads => {}
            Place::Feed(kind) => self.feed.update(cx, |feed, cx| feed.open(*kind, cx)),
            Place::Channel { id, tab } => {
                self.channel.update(cx, |channel, cx| channel.open(id.clone(), tab.clone(), cx));
            }
            Place::ChannelSearch { id, query } => {
                self.channel.update(cx, |channel, cx| channel.search(id.clone(), query.clone(), cx));
            }
            Place::Post(link) => self.post.update(cx, |post, cx| post.open(link.clone(), cx)),
            Place::Explore(page) => self.explore.update(cx, |explore, cx| explore.open(page, cx)),
            Place::Playlist(id) => self.playlist.update(cx, |playlist, cx| playlist.open(id.clone(), cx)),
            Place::Cleanup(list) => self.cleanup.update(cx, |page, cx| page.open(*list, cx)),
            Place::Short(_) => {}
            // `go` has opened its video instead.
            Place::Clip(_) => {}
            Place::Video { video_id, start, playlist, comment } => {
                start_video(cx);
                let mini = self.mini.take();
                self.shape_player(cx);
                if mini.as_ref() != Some(&place) {
                    self.tell_queue(&place, cx);
                    let is_kept = self.is_returning
                        && self.page.update(cx, |page, cx| page.come_back(video_id, playlist.as_ref(), cx));
                    if !is_kept {
                        want_comment(video_id, comment.as_deref(), cx);
                        self.page.update(cx, |page, cx| page.open(video_id.clone(), playlist.clone(), cx));
                    }
                }
                let is_playing = matches!(&mini, Some(Place::Video { video_id: playing, .. }) if playing == video_id);
                self.player.update(cx, |player, cx| match is_playing {
                    true if *start > 0.0 && mini.as_ref() != Some(&place) => player.seek(*start, cx),
                    true => {}
                    false => player.open(video_id.clone(), *start, cx),
                });
            }
            Place::Saved(video_id) => {
                let mini = self.mini.take();
                self.shape_player(cx);
                if mini.as_ref() != Some(&place) {
                    self.open_saved(video_id, &place, cx);
                }
            }
            Place::Search(query) => {
                self.field.update(cx, |field, cx| field.set_text(query.clone(), cx));
                self.search.update(cx, |search, cx| search.open(query.clone(), cx));
            }
        }
        match &place {
            Place::Video { .. } | Place::Saved(_) | Place::Search(_) => {}
            _ => self.field.update(cx, |field, cx| field.set_text(String::new(), cx)),
        }
        if !place.has_player() && self.mini.is_none() {
            self.player.update(cx, |player, cx| {
                player.close();
                // Whoever follows what plays has to hear that nothing does.
                cx.notify();
            });
            self.page.update(cx, |page, cx| page.cancel_up_next(cx));
        }
        // The player is closed by now, which the Short's sound waits for.
        if let Place::Short(link) = &place {
            self.shorts.update(cx, |shorts, cx| shorts.open(link.clone(), cx));
        }
        if self.place != place && self.find.read(cx).is_open() {
            let (window, find) = (self.window, self.find.clone());
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| find.update(cx, |find, cx| find.close(window, cx)));
            });
        }
        self.guide.update(cx, |guide, cx| guide.set_place(place.clone(), cx));
        went_to(place.kind());
        self.place = place;
        if !has_same_frame {
            self.change.fade();
        }
        self.change.land();
        match (was, self.stand()) {
            (Stand::Page, Stand::Corner) => {
                if !self.change.fly_player(cx) {
                    self.mini_entrance = Entrance::now();
                }
            }
            (Stand::Corner, Stand::Page) if is_playing_it || matches!(self.place, Place::Saved(_)) => {
                self.page.read(cx).slot.set(None);
                self.change.fly_player(cx);
            }
            (_, Stand::Page) => {
                if let Some(picture) = picture {
                    self.change.fly_picture(picture, cx);
                }
            }
            _ => {}
        }
        self.make_room(cx);
        self.share_playback(cx);
        // The title of the last page could be one that is covered by now.
        let window = self.window;
        cx.spawn(async move |this, cx| {
            let _ = window.update(cx, |_, window, cx| this.update(cx, |this, cx| this.show_title(window, cx)));
        })
        .detach();
        cx.notify();
    }

    fn make_room(&self, cx: &mut App) {
        let shelves: [&dyn AnyShelf; 7] =
            [&self.feed, &self.channel, &self.explore, &self.search, &self.playlist, &self.post, &self.page];
        make_room(&shelves, cx);
    }

    fn stand(&self) -> Stand {
        match () {
            () if self.pip.is_some() => Stand::Nowhere,
            () if self.mini.is_some() => Stand::Corner,
            () if self.place.has_player() => Stand::Page,
            () => Stand::Nowhere,
        }
    }

    // Whether the page is still loading what it's scrolled by.
    fn is_waiting(&self, cx: &App) -> bool {
        match self.place {
            Place::Feed(_) => self.feed.read(cx).is_waiting(cx),
            Place::Channel { .. } | Place::ChannelSearch { .. } => self.channel.read(cx).is_waiting(cx),
            Place::Explore(_) => self.explore.read(cx).is_waiting(cx),
            Place::Search(_) => self.search.read(cx).is_waiting(),
            Place::Video { .. } => self.page.read(cx).is_waiting(),
            Place::Post(_) => self.post.read(cx).is_waiting(),
            _ => false,
        }
    }

    // Nothing if everyone may see the page.
    fn cover(&self, cx: &App) -> Option<&'static str> {
        if self.is_uncovered || !covers(Cover::Pages, cx) {
            return None;
        }
        Some(match &self.place {
            Place::Feed(kind) => match kind {
                FeedKind::Home => "Home is covered",
                FeedKind::Subscriptions => "Subscriptions are covered",
                FeedKind::History => "Your history is covered",
                FeedKind::Playlists => "Your playlists are covered",
                FeedKind::YourVideos => "Your videos are covered",
                FeedKind::You => "Your page is covered",
            },
            Place::Downloads => "Your downloads are covered",
            Place::Cleanup(_) => "This page is covered",
            Place::Playlist(id) => match id.as_str() {
                "WL" => "Watch later is covered",
                "LL" => "Liked videos are covered",
                _ if self.playlist.read(cx).is_personal() => "This playlist is covered",
                _ => return None,
            },
            Place::Channel { .. } | Place::ChannelSearch { .. } if self.channel.read(cx).is_own(cx) => {
                "Your channel is covered"
            }
            _ => return None,
        })
    }

    fn uncover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_uncovered = true;
        // The button had it.
        window.focus(&self.player.read(cx).focus.clone(), cx);
        self.show_title(window, cx);
        cx.notify();
    }

    fn render_cover(&self, title: &'static str, theme: &Theme, cx: &Context<Self>) -> Div {
        let text = "Streamer mode is on. Click Show to see this page until you leave it.";
        let on_show = cx.listener(|this, _: &ClickEvent, window, cx| this.uncover(window, cx));
        cover_panel("show-page", title, text, theme, on_show)
    }

    fn follow_streamer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The paired devices may know the title of a download now, or not any more.
        self.share_playback(cx);
        let streamer = cx.global::<Streamer>();
        if streamer.is_settled() {
            let (is_on, is_by_itself) = (streamer.is_on(), streamer.is_on_by_itself());
            let was_on = self.was_streaming.replace(is_on);
            if was_on.is_some_and(|was_on| was_on != is_on) {
                self.is_uncovered = false;
                self.close_context_menu(cx);
                self.hover.update(cx, CardHover::leave);
                let notice = match (is_on, is_by_itself) {
                    (true, true) => "Streamer mode is on, because a program for streaming is running.",
                    (true, false) => "Streamer mode is on.",
                    (false, _) => "Streamer mode is off.",
                };
                self.show_notice(notice.into(), cx);
            }
        }
        self.show_title(window, cx);
        cx.notify();
    }

    // Plays it from the downloads.
    fn open_saved(&mut self, video_id: &str, place: &Place, cx: &mut Context<Self>) {
        self.tell_queue(place, cx);
        self.page.update(cx, |page, cx| page.open_saved(video_id.to_owned(), cx));
        self.player.update(cx, |player, cx| player.open_saved(video_id.to_owned(), 0.0, cx));
    }

    // Plays it where the video is now, big or small.
    fn play(&mut self, place: Place, cx: &mut Context<Self>) {
        match &place {
            Place::Video { video_id, start, playlist, .. } if self.mini.is_some() => {
                self.tell_queue(&place, cx);
                self.page.update(cx, |page, cx| page.open(video_id.clone(), playlist.clone(), cx));
                self.player.update(cx, |player, cx| player.open(video_id.clone(), *start, cx));
                self.mini = Some(place);
                cx.notify();
            }
            _ => self.go(place, cx),
        }
    }

    // Leaving a video for any other page moves it to the corner, unless it's over and nothing follows.
    fn keep_playing(&mut self, next: &Place, cx: &mut Context<Self>) {
        let is_leaving = self.place.has_player() && !next.has_player();
        let has_queue = !self.queue.read(cx).is_empty();
        if is_leaving && (self.pip.is_some() || has_queue || self.player.read(cx).can_go_on()) {
            self.mini = Some(self.place.clone());
            self.shape_player(cx);
        }
    }

    fn shape_player(&self, cx: &mut Context<Self>) {
        let shape = match &self.pip {
            Some(window) => Shape::Pip(window.window_id()),
            None if self.mini.is_some() => Shape::Mini,
            None => Shape::Page,
        };
        self.player.update(cx, |player, cx| player.set_shape(shape, cx));
    }

    fn open_pip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pip.is_some() || self.pip_load.is_some() {
            return;
        }
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        let ratio = self.player.read(cx).picture_ratio();
        let saved = cx.global::<Settings>().windows.pip.and_then(FloatingPlace::from_numbers);
        let Some(place) = saved.or_else(|| FloatingPlace::beside(window, ratio)) else { return };
        let options = WindowOptions {
            titlebar: Some(titlebar("Picture in picture")),
            // It gets its place, and its look, before it shows.
            show: false,
            focus: false,
            is_minimizable: false,
            inactive_frame_interval: None,
            ..Default::default()
        };
        let player = self.player.downgrade();
        let opened = cx.open_window(options, move |window, cx| cx.new(|cx| PipView::new(player, window, cx)));
        self.pip_load = Some(cx.spawn_in(window, async move |this, cx| {
            let opened = opened.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.pip_load = None;
                match opened {
                    Ok(window) => this.on_pip_opened(window, place, cx),
                    Err(error) => {
                        log::error!("picture-in-picture didn't open: {error:#}");
                        this.show_notice("Picture in picture didn't open. Try again.".into(), cx);
                        if is_window_hidden(window) {
                            this.pause(cx);
                        }
                    }
                }
            });
        }));
    }

    fn on_pip_opened(&mut self, window: WindowHandle<PipView>, place: FloatingPlace, cx: &mut Context<Self>) {
        // The video may have been closed meanwhile.
        let ratio = Some(self.player.read(cx)).filter(|player| player.is_open()).map(PlayerView::picture_ratio);
        if ratio.is_some() {
            self.pip = Some(window);
            self.shape_player(cx);
        }
        let _ = window.update(cx, |_, window, _| match ratio {
            Some(ratio) => float_window(window, ratio, place),
            None => window.remove_window(),
        });
        cx.notify();
    }

    // For when the app goes on without its window. Only a window of its own keeps a video playing.
    pub fn hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.voice.update(cx, |voice, cx| voice.close(window, cx));
        let is_wanted = cx.global::<Settings>().continues_in_pip;
        if is_wanted && self.has_video() && self.player.read(cx).is_playing() {
            self.open_pip(window, cx);
        }
        if self.pip.is_none() && self.pip_load.is_none() {
            self.pause(cx);
            self.media.update(cx, |media, _| media.let_go());
        }
        self.stop_autoscroll(cx);
        self.hover.update(cx, CardHover::leave);
        hide_window(window, cx);
    }

    pub fn pause(&self, cx: &mut Context<Self>) {
        self.shorts.update(cx, ShortsPage::pause);
        self.page.update(cx, |page, cx| page.cancel_up_next(cx));
        self.player.update(cx, |player, cx| {
            if !player.has_ended() {
                player.pause(cx);
            }
        });
    }

    // The video goes on in this window.
    fn leave_pip(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.pip.is_some() {
            self.close_pip(cx);
            bring_to_front(window, cx);
        }
    }

    fn close_pip(&mut self, cx: &mut Context<Self>) {
        let Some(pip) = self.pip.take() else { return };
        let _ = pip.update(cx, |_, window, cx| {
            PlaceKeeper::save(window, keep_pip, cx);
            window.remove_window();
        });
        self.shape_player(cx);
        cx.notify();
    }

    fn pull_mini(&mut self, pull: Pull, window: &Window, cx: &mut Context<Self>) {
        self.mini_frame.pull(pull, window, cx);
        cx.notify();
    }

    // The player hears about these itself, unless it's in another window.
    fn on_key_up(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.pip.is_some() {
            self.player.update(cx, |player, cx| player.on_key_up(event, window, cx));
        }
    }

    fn open_mini(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.place.has_player() {
            return;
        }
        let this = cx.weak_entity();
        let shrink = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, Self::shrink);
        };
        if window.is_fullscreen() {
            Zoom::toggle_with(window, cx, Some(Box::new(shrink)));
        } else {
            self.shrink(cx);
        }
    }

    fn shrink(&mut self, cx: &mut Context<Self>) {
        let visit = self.way.update(cx, Way::leave_videos);
        let visit = visit.unwrap_or(Visit { place: Place::HOME, scroll: None, title: PageTitle::default() });
        self.return_to(visit, cx);
    }

    fn close_mini(&mut self, cx: &mut Context<Self>) {
        self.mini = None;
        self.queue.update(cx, |queue, cx| queue.clear(cx));
        self.player.update(cx, |player, cx| {
            player.close();
            // Whoever follows what plays has to hear that nothing does.
            cx.notify();
        });
        self.shape_player(cx);
        self.page.update(cx, |page, cx| page.cancel_up_next(cx));
        self.share_playback(cx);
        cx.notify();
    }

    // For the list of pages to go back to.
    fn page_title(&self, cx: &App) -> PageTitle {
        let (text, is_personal) = match &self.place {
            Place::Video { video_id, .. } => {
                let page = self.page.read(cx);
                (page.plain_title(), !page.is_public(video_id))
            }
            Place::Saved(_) => (self.page.read(cx).plain_title(), true),
            Place::Channel { .. } | Place::ChannelSearch { .. } => {
                let channel = self.channel.read(cx);
                (channel.title().map(|title| title.to_owned().into()), channel.is_own(cx))
            }
            Place::Playlist(_) => {
                let playlist = self.playlist.read(cx);
                (playlist.title().map(|title| title.to_owned().into()), playlist.is_personal())
            }
            Place::Explore(_) => (self.explore.read(cx).title(cx).map(|title| title.to_owned().into()), false),
            Place::Search(query) => (Some(query.clone().into()), true),
            Place::Short(_) => (self.shorts.read(cx).title(cx).map(|title| title.to_owned().into()), true),
            Place::Post(_) => (self.post.read(cx).title(cx).map(|title| title.to_owned().into()), true),
            // Their names say it all.
            Place::Feed(_) | Place::Cleanup(_) | Place::Settings | Place::Downloads | Place::Clip(_) => (None, false),
        };
        PageTitle { text, is_personal }
    }

    fn show_title(&self, window: &mut Window, cx: &App) {
        let (video, feed);
        let title = match self.place {
            Place::Video { .. } | Place::Saved(_) => {
                video = self.page.read(cx).title(cx);
                video.as_deref()
            }
            Place::Downloads => Some("Downloads"),
            Place::Channel { .. } | Place::ChannelSearch { .. }
                if covers(Cover::Account, cx) && self.channel.read(cx).is_own(cx) =>
            {
                Some(YOU)
            }
            Place::Channel { .. } | Place::ChannelSearch { .. } => self.channel.read(cx).title(),
            Place::Post(_) => self.post.read(cx).title(cx),
            Place::Explore(_) => self.explore.read(cx).title(cx),
            Place::Playlist(_) if self.cover(cx).is_some() => Some("Playlist"),
            Place::Playlist(_) => self.playlist.read(cx).title(),
            Place::Feed(_) => {
                feed = self.feed.read(cx).title(cx);
                feed.as_deref()
            }
            Place::Cleanup(_) => Some(self.cleanup.read(cx).title()),
            Place::Short(_) => self.shorts.read(cx).title(cx),
            Place::Search(_) | Place::Settings | Place::Clip(_) => None,
        };
        match title {
            Some(title) => {
                let title = without_handles(&title.to_owned().into(), cx);
                window.set_window_title(&format!("{title} - FerrisTube"));
            }
            None => window.set_window_title("FerrisTube"),
        }
    }

    pub fn show_notice(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.notice = text;
        self.notice_look.set(true);
        self.has_undo = false;
        self.notice_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTICE_TIME).await;
            let _ = this.update(cx, |this, cx| {
                this.notice_look.set(false);
                if this.has_undo {
                    this.queue.update(cx, |queue, _| queue.forget_removed());
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    // For when someone else is signed in, or nobody. Leaves the video playing.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.is_uncovered = false;
        self.way.update(cx, Way::forget_titles);
        self.page.update(cx, |page, _| page.forget_kept());
        self.save.update(cx, SaveMenu::close);
        self.hover.update(cx, CardHover::forget);
        self.notifications.update(cx, NotificationsPanel::forget);
        self.why.update(cx, WhyDialog::drop_question);
        self.report.update(cx, ReportDialog::drop_report);
        self.post.update(cx, PostView::forget);
        self.search.update(cx, |search, _| search.forget());
        self.feed.update(cx, |feed, cx| feed.forget(cx));
        self.channel.update(cx, |channel, _| channel.forget());
        self.explore.update(cx, |explore, _| explore.forget());
        self.playlist.update(cx, |playlist, cx| playlist.forget(cx));
        self.cleanup.update(cx, |page, cx| page.forget(cx));
        self.shorts.update(cx, |shorts, cx| shorts.forget(cx));
        self.guide.update(cx, |guide, cx| guide.reload(cx));
        // Its page would come back with the video.
        if let Some(Place::Video { video_id, playlist, .. }) = self.mini.clone() {
            self.page.update(cx, |page, cx| page.open(video_id, playlist, cx));
        }
        match self.place.clone() {
            Place::Settings | Place::Downloads | Place::Saved(_) | Place::Clip(_) => {}
            Place::Feed(kind) => self.feed.update(cx, |feed, cx| feed.open(kind, cx)),
            Place::Channel { id, tab } => self.channel.update(cx, |channel, cx| channel.open(id, tab, cx)),
            Place::ChannelSearch { id, query } => {
                self.channel.update(cx, |channel, cx| channel.search(id, query, cx));
            }
            Place::Post(link) => self.post.update(cx, |post, cx| post.open(link, cx)),
            Place::Explore(page) => self.explore.update(cx, |explore, cx| explore.open(&page, cx)),
            Place::Playlist(id) => self.playlist.update(cx, |list, cx| list.open(id, cx)),
            Place::Cleanup(list) => self.cleanup.update(cx, |page, cx| page.open(list, cx)),
            Place::Short(link) => self.shorts.update(cx, |shorts, cx| shorts.open(link, cx)),
            Place::Video { video_id, playlist, .. } => {
                self.page.update(cx, |page, cx| page.open(video_id, playlist, cx));
            }
            Place::Search(query) => self.search.update(cx, |search, cx| search.open(query, cx)),
        }
    }

    // The same pages, with what YouTube sends now.
    fn reload(&mut self, change: Changed, cx: &mut Context<Self>) {
        // Unless it's already on its way there.
        self.returning = self.returning.or_else(|| ScrollPlace::of(&self.scroller(cx)?));
        self.page.update(cx, |page, _| page.forget_kept());
        self.hover.update(cx, CardHover::forget);
        self.notifications.update(cx, NotificationsPanel::forget);
        self.why.update(cx, WhyDialog::drop_question);
        self.report.update(cx, ReportDialog::drop_report);
        self.post.update(cx, PostView::forget);
        self.search.update(cx, |search, _| search.forget());
        self.feed.update(cx, |feed, cx| feed.forget(cx));
        self.channel.update(cx, |channel, _| channel.forget());
        self.explore.update(cx, |explore, _| explore.forget());
        self.playlist.update(cx, PlaylistPage::drop_page);
        self.guide.update(cx, Guide::follow_language);
        match change {
            Changed::Pages => self.shorts.update(cx, ShortsPage::reload),
            Changed::Videos => self.shorts.update(cx, |shorts, cx| shorts.forget(cx)),
        }
        if let Some(Place::Video { video_id, playlist, .. }) = self.mini.clone() {
            self.page.update(cx, |page, cx| page.open(video_id, playlist, cx));
        }
        match self.place.clone() {
            // Nothing here comes from YouTube, but the words of the top bar come with a page.
            Place::Settings | Place::Downloads | Place::Saved(_) | Place::Cleanup(_) | Place::Clip(_) => {
                if change == Changed::Pages {
                    self.feed.update(cx, |feed, cx| feed.open(FeedKind::Home, cx));
                }
            }
            Place::Feed(kind) => self.feed.update(cx, |feed, cx| feed.open(kind, cx)),
            Place::Channel { id, tab } => self.channel.update(cx, |channel, cx| channel.open(id, tab, cx)),
            Place::ChannelSearch { id, query } => {
                self.channel.update(cx, |channel, cx| channel.search(id, query, cx));
            }
            Place::Post(link) => self.post.update(cx, |post, cx| post.open(link, cx)),
            Place::Explore(page) => self.explore.update(cx, |explore, cx| explore.open(&page, cx)),
            Place::Playlist(id) => self.playlist.update(cx, |list, cx| list.open(id, cx)),
            Place::Short(link) => self.shorts.update(cx, |shorts, cx| shorts.open(link, cx)),
            Place::Video { video_id, playlist, .. } => {
                self.page.update(cx, |page, cx| page.open(video_id, playlist, cx));
            }
            Place::Search(query) => self.search.update(cx, |search, cx| search.open(query, cx)),
        }
        let is_saved = self.player.read(cx).offline().is_some_and(|offline| !offline.is_instead);
        if change == Changed::Videos && self.has_video() && !is_saved {
            self.player.update(cx, |player, cx| player.retry(cx));
        }
    }

    // Before the page is drawn, so that nobody sees it at its top first.
    fn go_on_returning(&mut self, cx: &App) {
        let Some(place) = self.returning else { return };
        if self.is_waiting(cx) {
            return;
        }
        let Some(scroller) = self.scroller(cx) else { return };
        if place.restore(&scroller) {
            self.returning = None;
        }
    }

    fn scroller(&self, cx: &App) -> Option<Scroller> {
        if self.cover(cx).is_some() {
            return None;
        }
        match self.place {
            Place::Feed(_) => self.feed.read(cx).scroller(),
            Place::Settings => self.settings.read(cx).scroller(),
            Place::Channel { .. } | Place::ChannelSearch { .. } => self.channel.read(cx).scroller(cx),
            Place::Post(_) => Some(self.post.read(cx).scroller()),
            Place::Explore(_) => self.explore.read(cx).scroller(cx),
            Place::Playlist(_) => self.playlist.read(cx).scroller(),
            Place::Cleanup(_) => Some(self.cleanup.read(cx).scroller(cx)),
            Place::Video { .. } | Place::Saved(_) => Some(self.page.read(cx).scroller()),
            Place::Downloads => Some(self.downloads.read(cx).scroller()),
            Place::Search(_) => self.search.read(cx).scroller(),
            Place::Short(_) | Place::Clip(_) => None,
        }
    }

    fn start_autoscroll(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if !cx.global::<Settings>().feel.middle_click_scrolling {
            return;
        }
        self.autoscroll = self.scroller(cx).and_then(|scroller| Autoscroll::start(scroller, event.position));
        cx.notify();
    }

    fn stop_autoscroll(&mut self, cx: &mut Context<Self>) {
        if self.autoscroll.take().is_some() {
            cx.notify();
        }
    }

    fn render_autoscroll(&mut self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let autoscroll = self.autoscroll.as_mut()?;
        if autoscroll.step(window.mouse_position()) {
            window.request_animation_frame();
        }
        let view = autoscroll.view(cx.global::<Theme>());
        Some(
            view.on_mouse_move(cx.listener(|_, _, _, cx| cx.notify()))
                .on_any_mouse_down(cx.listener(|this, _, _, cx| {
                    this.stop_autoscroll(cx);
                    cx.stop_propagation();
                }))
                .on_mouse_up(
                    MouseButton::Middle,
                    cx.listener(|this, _, _, cx| {
                        if this.autoscroll.as_ref().is_some_and(Autoscroll::is_drag) {
                            this.stop_autoscroll(cx);
                        }
                    }),
                )
                .on_scroll(cx.listener(|this, _, _, cx| this.stop_autoscroll(cx))),
        )
    }

    // The keys belong to a menu while it's open, whatever has the focus.
    fn on_menu_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.context_menu.as_mut().filter(|menu| menu.is_open()) else { return };
        if let Some(action) = menu.on_key(&event.keystroke.key) {
            self.act(action, cx);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.autoscroll.is_some() {
            self.stop_autoscroll(cx);
            cx.stop_propagation();
            return;
        }
        let is_in_queue = self.page.read(cx).queue_panel().read(cx).focus.is_focused(window);
        let is_typing = !is_in_queue && !self.player.read(cx).focus.is_focused(window);
        let modifiers = event.keystroke.modifiers;
        // With both held, a keyboard can write letters.
        let writes_nothing = !is_typing || modifiers.control != modifiers.alt;
        let shortcut = Shortcut::of(&event.keystroke).filter(|_| writes_nothing);
        match shortcut {
            Some(Shortcut::GoBack) => self.walk(Toward::Back, 1, cx),
            Some(Shortcut::GoForward) => self.walk(Toward::Ahead, 1, cx),
            Some(Shortcut::Reload) if event.is_held => {}
            Some(Shortcut::Reload) => self.reload_page(cx),
            _ => {}
        }
        if matches!(shortcut, Some(Shortcut::GoBack | Shortcut::GoForward | Shortcut::Reload)) {
            return cx.stop_propagation();
        }
        // From a field too, unless the person gave it a key that writes something there.
        if let Some(shortcut @ (Shortcut::Find | Shortcut::FindNext | Shortcut::FindPrevious)) =
            Shortcut::of(&event.keystroke)
            && (writes_nothing || event.keystroke.key_char.is_none())
        {
            self.find_on_page(shortcut, window, cx);
            cx.stop_propagation();
            return;
        }
        if writes_nothing && Shortcut::of(&event.keystroke) == Some(Shortcut::StreamerMode) {
            Streamer::toggle(cx);
            cx.stop_propagation();
            return;
        }
        // From a field or a card too, where the player's other keys mean something else.
        let is_for_pip = Shortcut::of(&event.keystroke) == Some(Shortcut::PictureInPicture);
        if writes_nothing && is_for_pip && !event.is_held && self.has_video() {
            self.open_pip(window, cx);
            cx.stop_propagation();
            return;
        }
        if writes_nothing && self.change_size(Shortcut::of(&event.keystroke), cx) {
            cx.stop_propagation();
            return;
        }
        if !is_typing && !is_in_queue && event.keystroke.key == "tab" && self.focus_queue(window, cx) {
            cx.stop_propagation();
            return;
        }
        if self.has_controls() && !event.keystroke.modifiers.control && !event.keystroke.modifiers.alt {
            match event.keystroke.key.as_str() {
                "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
                "tab" => window.focus_next(cx),
                "escape" if is_typing => window.focus(&self.player.read(cx).focus.clone(), cx),
                _ => return self.on_other_key(event, is_typing, window, cx),
            }
            cx.stop_propagation();
            return;
        }
        self.on_other_key(event, is_typing, window, cx);
    }

    // For what another device plays. Space and the arrows scroll the page while no video is open here.
    fn on_key_there(&self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let keys_of_page = ["space", "left", "right", "up", "down"];
        if !self.has_video() && keys_of_page.contains(&event.keystroke.key.as_str()) {
            return false;
        }
        let Some(key) = Shortcut::of(&event.keystroke).and_then(Key::of) else { return false };
        if event.is_held && matches!(key, Key::Press(Press::Toggle) | Key::Mute) {
            return Devices::of(cx).read(cx).with_keys().is_some();
        }
        self.press_there(key, cx)
    }

    // Of everything in the window. Returns false for other shortcuts.
    fn change_size(&mut self, shortcut: Option<Shortcut>, cx: &mut Context<Self>) -> bool {
        let feel = &cx.global::<Settings>().feel;
        let size = match shortcut {
            Some(Shortcut::LargerSize) => feel.next_size(true),
            Some(Shortcut::SmallerSize) => feel.next_size(false),
            Some(Shortcut::UsualSize) => Some(SavedFeel::default().size),
            _ => return false,
        };
        if let Some(size) = size {
            cx.global_mut::<Settings>().feel.size = size;
            cx.global::<Settings>().save(cx);
            self.show_notice(format!("Size: {size}%").into(), cx);
        }
        true
    }

    // Whether Tab goes through the page.
    fn has_controls(&self) -> bool {
        self.place.has_player()
            || matches!(
                self.place,
                Place::Feed(_)
                    | Place::Playlist(_)
                    | Place::Downloads
                    | Place::Channel { .. }
                    | Place::ChannelSearch { .. }
                    | Place::Post(_)
                    | Place::Explore(_)
                    | Place::Search(_)
            )
    }

    fn on_other_key(&mut self, event: &KeyDownEvent, is_typing: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !is_typing && Shortcut::of(&event.keystroke) == Some(Shortcut::Search) {
            self.focus_search(window, cx);
            cx.stop_propagation();
            return;
        }
        if is_typing {
            return;
        }
        if Shortcut::of(&event.keystroke) == Some(Shortcut::VoiceSearch) {
            self.open_voice(window, cx);
            cx.stop_propagation();
            return;
        }
        if self.on_key_there(event, cx) {
            cx.stop_propagation();
            return;
        }
        if matches!(self.place, Place::Short(_)) {
            if self.shorts.update(cx, |shorts, cx| shorts.on_key(event, window, cx)) {
                cx.stop_propagation();
            }
            return;
        }
        if self.place.has_player() && self.page.update(cx, |page, cx| page.on_full_screen_key(event, window, cx)) {
            cx.stop_propagation();
            return;
        }
        // The arrows, Space, Home and End belong to the player while there is a video.
        let has_video = self.has_video();
        let scroller = self.scroller(cx);
        let scrolls = |window: &mut Window, cx: &mut Context<Self>| {
            scroller.as_ref().is_some_and(|scroller| scroller.scroll_by_key(&event.keystroke, window, cx))
        };
        let has_scrolled = !has_video && scrolls(window, cx);
        let is_used = has_scrolled || self.player.update(cx, |player, cx| player.on_key(event, window, cx));
        let has_scrolled = has_scrolled || (!is_used && has_video && scrolls(window, cx));
        if has_scrolled {
            self.returning = None;
        }
        if is_used || has_scrolled {
            cx.stop_propagation();
        }
    }

    // What Ctrl+F searches now, and where its bar can be.
    fn find_target(&self, mini: Option<Bounds<Pixels>>, window: &Window, cx: &App) -> Option<(Target, FindRoom)> {
        if self.cover(cx).is_some() || window.is_fullscreen() {
            return None;
        }
        let view = window.viewport_size();
        let below_top_bar = |width: Pixels| {
            let left = if cx.direction().is_rtl() { px(0.0) } else { view.width - width };
            Bounds::new(point(left, px(TOP_BAR)), size(width, view.height - px(TOP_BAR)))
        };
        let beside_guide = below_top_bar(px(page_width(window, cx)));
        let mut player = None;
        let (target, page) = match self.place {
            Place::Feed(_) => (Target::of(&self.feed), beside_guide),
            Place::Channel { .. } | Place::ChannelSearch { .. } => (Target::of(&self.channel), beside_guide),
            Place::Post(_) => (Target::of(&self.post), beside_guide),
            Place::Playlist(_) => (Target::of(&self.playlist), beside_guide),
            Place::Search(_) => (Target::of(&self.search), beside_guide),
            Place::Video { .. } if self.page.read(cx).can_find(cx) => {
                player = self.page.read(cx).player_place.get();
                (Target::of(&self.page), below_top_bar(view.width))
            }
            _ => return None,
        };
        Some((target, FindRoom { page, player, miniplayer: mini }))
    }

    fn find_on_page(&mut self, shortcut: Shortcut, window: &mut Window, cx: &mut Context<Self>) {
        let Some((target, room)) = self.find_target(None, window, cx) else { return };
        // A dialog or a menu lies over the page.
        if window.is_covered(room.page) {
            return;
        }
        self.find.update(cx, |find, cx| {
            if shortcut == Shortcut::Find || !find.is_open() {
                find.open(target, window, cx);
            }
            if shortcut != Shortcut::Find {
                find.step(shortcut == Shortcut::FindNext, window, cx);
            }
        });
    }

    fn follow_find(&self, mini: Option<Bounds<Pixels>>, window: &Window, cx: &mut Context<Self>) {
        if self.find.read(cx).is_open() {
            let target = self.find_target(mini, window, cx);
            self.find.update(cx, |find, cx| find.follow(target, window, cx));
        }
    }

    fn follow_see_through(window: &Window, cx: &mut App) {
        let settings = cx.global::<Settings>();
        let share = settings.feel.see_through();
        let share = if share > 0.0 && window.can_show_backdrop() { share } else { 0.0 };
        if share != cx.global::<Theme>().see_through {
            cx.set_global(Theme::seen_through(settings.appearance, window.appearance(), share, cx));
            cx.refresh_windows();
        }
    }

    // The desktop blurs what shows, if it can.
    fn show_backdrop(&mut self, backdrop: Option<Hsla>, window: &mut Window) {
        window.set_backdrop(backdrop);
        if replace(&mut self.is_seen_through, backdrop.is_some()) != backdrop.is_some() {
            window.set_background_appearance(if backdrop.is_some() {
                WindowBackgroundAppearance::Blurred
            } else {
                WindowBackgroundAppearance::Opaque
            });
        }
    }

    fn focus_queue(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_here = if self.mini.is_some() { self.pip.is_none() } else { self.has_video() };
        let panel = self.page.read(cx).queue_panel().read(cx);
        if window.is_fullscreen() {
            return is_here && self.page.update(cx, |page, cx| page.focus_lists(window, cx));
        }
        let can_focus = is_here && panel.has_rows();
        let focus = can_focus.then(|| panel.focus.clone());
        if let Some(focus) = &focus {
            window.focus(focus, cx);
        }
        focus.is_some()
    }

    // The queue below the miniplayer, and the width that leaves room for it.
    fn fit_mini(
        &self,
        bar: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (f32, f32, Option<impl IntoElement + use<>>) {
        let width = self.mini_frame.width(window, cx);
        let panel = self.page.read(cx).queue_panel().clone();
        if self.mini.is_none() || self.pip.is_some() || !panel.read(cx).is_shown() {
            return (width, 0.0, None);
        }
        let space = f32::from(window.viewport_size().height) - TOP_BAR - 2.0 * MINI_MARGIN - QUEUE_GAP - bar;
        let width = MiniFrame::fit_above(width, space - QUEUE_BAR);
        let room = Room { max_height: space - MiniFrame::height(width), beside: Beside::Miniplayer };
        let height = panel.update(cx, |panel, cx| panel.fit(room, false, window, cx));
        (width, QUEUE_GAP + height, Some(div().mt(px(QUEUE_GAP)).rounded(px(12.0)).shadow_lg().child(panel)))
    }

    fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.focus(window, cx));
    }

    fn render_top_bar(&self, window: &Window, cx: &Context<Self>) -> Div {
        let accounts = self.accounts.read(cx);
        let photo = accounts.current().and_then(|entry| entry.photo.clone());
        let account = if accounts.is_signed_in() {
            AccountState::SignedIn(photo.filter(|_| !covers(Cover::Account, cx)))
        } else if accounts.is_signing_in() {
            AccountState::SigningIn
        } else {
            AccountState::SignedOut
        };
        let guide = self.guide.clone();
        let on_guide = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            guide.update(cx, |guide, cx| guide.toggle(window, cx));
        };
        let on_logo = cx.listener(|this, _, _, cx| this.go_home(cx));
        let menu = self.account_menu.clone();
        let on_account =
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| menu.update(cx, |menu, cx| menu.toggle(cx));
        let panel = self.notifications.clone();
        let menu = self.account_menu.clone();
        let is_signed_in = accounts.is_signed_in();
        let on_button = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            if is_signed_in {
                panel.update(cx, |panel, cx| panel.toggle(window, cx));
            } else {
                menu.update(cx, |menu, cx| menu.toggle_menu(cx));
            }
        };
        let bar = TopBar {
            field: self.field.clone(),
            way: self.way.clone(),
            account,
            unseen: self.notifications.read(cx).count(),
            downloads: self.downloads_button.clone(),
            is_at_settings: self.place == Place::Settings,
            has_update: self.has_update,
            on_create: Box::new(cx.listener(|this, event: &ClickEvent, window, cx| {
                let channel = this.accounts.read(cx).current().and_then(|entry| entry.channel_id.clone());
                let entries = create_menu(channel);
                this.create
                    .update(cx, |menu, cx| menu.open(point(event.position().x, px(TOP_BAR)), entries, window, cx));
            })),
            on_settings: Box::new(cx.listener(|this, _, _, cx| this.go(Place::Settings, cx))),
            on_voice: Box::new(cx.listener(|this, _, window, cx| this.open_voice(window, cx))),
            shade: self.page.read(cx).shade(window, cx),
        };
        top_bar(bar, on_guide, on_logo, on_button, on_account, window, cx)
    }
}

impl Root {
    fn render_save_menu(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        self.save.read(cx).look(cx)?;
        let menu = anchored().position(self.save_position).snap_to_window_with_margin(px(SAVE_MENU_MARGIN));
        Some(deferred(menu.child(self.save.clone())).with_priority(2))
    }

    fn render_notice(&self, bottom: f32, theme: &Theme, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let look = self.notice_look.look(cx)?;
        look.follow(window);
        let card = if self.update_card.read(cx).is_shown() { CARD_WIDTH + MINI_MARGIN } else { 0.0 };
        let room = window.viewport_size().width - px(card + 2.0 * MINI_MARGIN);
        let undo = (self.has_undo && !look.is_leaving && self.queue.read(cx).can_undo()).then(|| {
            div()
                .id("undo")
                .flex_none()
                .cursor_pointer()
                .font_weight(FontWeight::MEDIUM)
                .hover(|undo| undo.underline())
                .child("Undo")
                .on_click(cx.listener(|this, _, _, cx| this.undo_removal(cx)))
        });
        Some(
            div()
                .when(!look.is_leaving, InteractiveElement::occlude)
                .opacity(look.value)
                .flex()
                .gap_6()
                .max_w(px(480.0).min(room))
                .absolute()
                .left_4()
                .bottom(px(bottom - NOTICE_RISE * (1.0 - look.value)))
                .px_4()
                .py_3()
                .rounded(px(8.0))
                .bg(theme.inverse)
                .text_color(theme.inverse_text)
                .text_size(px(14.0))
                .child(div().min_w_0().child(self.notice.clone()))
                .children(undo),
        )
    }
}

// The player on its way, which nobody can press before it has arrived.
fn render_flying(player: Entity<PlayerView>, place: Bounds<Pixels>, origin: Point<Pixels>) -> Div {
    let player = div()
        .absolute()
        .left(place.left() - origin.x)
        .top(place.top() - origin.y)
        .w(place.size.width)
        .h(place.size.height)
        .child(player)
        .child(div().absolute().inset_0().occlude());
    div().absolute().inset_0().direction(Direction::LeftToRight).child(player)
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if take(&mut self.leaves_full_screen) && window.is_fullscreen() {
            window.defer(cx, |window, _| window.toggle_fullscreen());
        }
        // The window fills the display already, but the page hasn't got there yet.
        let zoom = Zoom::look(cx).filter(|zoom| zoom.is_full());
        let autoscroll = self.render_autoscroll(window, cx);
        // The page isn't drawn in full screen, so nothing on it can have got the focus.
        if !window.is_fullscreen()
            && let Some(Scroller::Page(handle)) = self.scroller(cx)
        {
            self.focus_scroll.follow(&handle, window, cx);
        }
        if window.is_fullscreen() || zoom.is_some() || Zoom::is_copying(cx) {
            self.change.stop();
        }
        self.go_on_returning(cx);
        if self.update_card.read(cx).is_shown() && must_hide(self, window, cx) {
            self.update_card.update(cx, |card, cx| card.make_way(window, cx));
        }
        let has_mini = self.mini.is_some() && self.pip.is_none();
        let has_own_video = self.has_video() || matches!(self.place, Place::Short(_));
        let bar = self.device_bar.update(cx, |bar, cx| bar.fit(has_own_video, cx));
        self.shorts.update(cx, |shorts, cx| shorts.leave_room(bar, cx));
        let (mini_width, queue_height, mini_queue) = self.fit_mini(bar, window, cx);
        let mini_height = MiniFrame::height(mini_width);
        let mini_up_next =
            has_mini.then(|| self.page.update(cx, |page, cx| page.up_next_over(mini_height, cx))).flatten();
        let theme = cx.global::<Theme>().clone();
        window.set_text_selection_color(selection::color(cx));
        // Below the top bar too, which the page itself ends at.
        let glow = self.player.read(cx).render_glow(window, cx);
        let is_short = matches!(self.place, Place::Short(_));
        let backdrop = if is_short { theme.background.into() } else { black(1.0) };
        let backdrop = Zoom::backdrop(backdrop, cx);
        let page_on_top = Zoom::page_on_top(cx);
        let opacity = zoom.map_or(1.0, Look::controls);
        let meter = if cx.global::<Settings>().feel.shows_frame_rate { FrameMeter::view(window, cx) } else { None };
        // Full screen has only the video behind everything.
        let see_through =
            theme.backdrop().filter(|_| !window.is_fullscreen() && zoom.is_none() && !Zoom::is_copying(cx));
        self.show_backdrop(see_through, window);
        let has_background = see_through.is_none() && zoom.is_none() && !Zoom::is_copying(cx);
        let root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .image_cache(self.images.clone())
            .font_family(theme.font.clone())
            .when(has_background, |root| root.bg(theme.background))
            .text_color(theme.text)
            .track_focus(&self.player.read(cx).focus)
            .capture_key_down(cx.listener(Self::on_menu_key))
            .on_key_down(cx.listener(Self::on_key))
            .on_key_up(cx.listener(Self::on_key_up))
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, _| {
                if event.button == MouseButton::Right {
                    this.is_on_selection = window.is_text_selected_at(event.position);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if this.is_on_selection {
                        this.context_menu = Some(ContextMenu::selection(event.position));
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, _, cx| this.walk(Toward::Back, 1, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| this.walk(Toward::Ahead, 1, cx)),
            )
            .children(backdrop)
            .children(glow)
            .children(page_on_top);
        if zoom.is_some_and(Look::is_leaving) && !is_short {
            return root.child(div().size_full().opacity(0.0).child(self.player.clone()));
        }
        if window.is_fullscreen() && self.place.has_player() {
            self.follow_find(None, window, cx);
            let page = div().size_full().opacity(opacity).child(self.page.clone());
            return root
                .child(page)
                .child(self.find.clone())
                .children(self.context_menu.as_ref().map(|menu| menu.view(window, cx)))
                .children(self.render_save_menu(cx))
                .child(self.share.clone())
                .child(self.download_dialog.clone())
                .child(self.voice.clone())
                .child(self.why.clone())
                .child(self.report.clone())
                .child(self.install.clone())
                .child(self.collaborators.clone())
                .child(self.account_menu.clone())
                .child(self.pairing.clone())
                .child(self.help.clone())
                .child(self.tv_window.clone())
                .children(meter)
                .children(self.render_notice(ABOVE_CONTROLS, &theme, window, cx));
        }
        let view = window.viewport_size();
        let mini_left =
            if cx.direction().is_rtl() { px(MINI_MARGIN) } else { view.width - px(MINI_MARGIN + mini_width) };
        let corner = Bounds::new(
            point(mini_left, view.height - px(MINI_MARGIN + bar + queue_height + mini_height)),
            size(px(mini_width), px(mini_height)),
        );
        self.follow_find(has_mini.then_some(corner), window, cx);
        let mini_flight = if has_mini { self.change.player(Some(corner), window, cx) } else { None };
        let is_on_page = self.stand() == Stand::Page;
        let flying = if is_on_page { self.change.player(self.page.read(cx).slot.get(), window, cx) } else { None };
        self.page.update(cx, |page, _| page.is_player_away = flying.is_some());
        let cover = self.cover(cx).map(|title| self.render_cover(title, &theme, cx).into_any_element());
        let content = match self.place {
            _ if cover.is_some() => div().size_full().children(cover).into_any_element(),
            Place::Feed(_) => self.feed.clone().into_any_element(),
            Place::Settings => self.settings.clone().into_any_element(),
            Place::Channel { .. } | Place::ChannelSearch { .. } => self.channel.clone().into_any_element(),
            Place::Post(_) => self.post.clone().into_any_element(),
            Place::Explore(_) => self.explore.clone().into_any_element(),
            Place::Playlist(_) => self.playlist.clone().into_any_element(),
            Place::Cleanup(_) => self.cleanup.clone().into_any_element(),
            Place::Video { .. } | Place::Saved(_) | Place::Clip(_) => self.page.clone().into_any_element(),
            Place::Downloads => self.downloads.clone().into_any_element(),
            Place::Search(_) => self.search.clone().into_any_element(),
            Place::Short(_) => self.shorts.clone().into_any_element(),
        };
        let is_bare = self.is_bare(window, cx);
        let save_menu = self.render_save_menu(cx);
        let page_opacity = self.change.opacity(window, cx);
        let picture = self.change.picture(window, cx).map(|picture| {
            div().absolute().inset_0().direction(Direction::LeftToRight).overflow_hidden().child(picture)
        });
        let mini_opacity = if has_mini { self.mini_entrance.follow(window, cx) } else { 1.0 };
        let top_bar = (!is_bare).then(|| self.render_top_bar(window, cx).selectable(false));
        root.children(top_bar)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_row_reverse()
                    .flex_1()
                    .min_h_0()
                    .selectable(false)
                    .opacity(opacity)
                    .child(
                        div()
                            .text_area(("page", self.page_count))
                            .selectable(true)
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .opacity(page_opacity)
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(|this, event, _, cx| this.start_autoscroll(event, cx)),
                            )
                            // The keys go on working for the player after a click on a button.
                            .when(self.has_controls(), |page| {
                                page.capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                                    window.prevent_default();
                                    window.focus(&this.player.read(cx).focus.clone(), cx);
                                }))
                            })
                            .child(content),
                    )
                    .children((!is_bare).then(|| self.guide.clone()))
                    .children(window_scrollbar(self.scroller(cx), cx))
                    .children(picture),
            )
            .when(bar > 0.0 && !is_bare, |root| root.child(div().flex_none().child(self.device_bar.clone())))
            .children(has_mini.then(|| {
                let root = cx.weak_entity();
                let handles = self.mini_frame.handles(move |pull, window, cx| {
                    let _ = root.update(cx, |this, cx| this.pull_mini(pull, window, cx));
                });
                div()
                    .absolute()
                    .right_4()
                    .bottom(px(MINI_MARGIN + bar))
                    .w(px(mini_width))
                    .occlude()
                    .opacity(mini_opacity)
                    .child(
                        div()
                            .relative()
                            .h(px(mini_height))
                            .rounded(px(12.0))
                            .shadow_lg()
                            .child(match mini_flight {
                                Some(place) => render_flying(self.player.clone(), place, corner.origin),
                                None => div().size_full().child(self.player.clone()),
                            })
                            .children(mini_up_next)
                            .child(handles),
                    )
                    .children(mini_queue)
            }))
            .children(flying.map(|place| render_flying(self.player.clone(), place, Point::default())))
            .child(div().absolute().right_4().bottom(px(MINI_MARGIN + bar)).child(self.update_card.clone()))
            .children(self.returning.map(|_| {
                let root = cx.weak_entity();
                watch_mouse(move |cx| {
                    let _ = root.update(cx, |root, _| root.returning = None);
                })
            }))
            .child(self.find.clone())
            .children(autoscroll)
            .children(self.context_menu.as_ref().map(|menu| menu.view(window, cx)))
            .children(save_menu)
            .child(self.share.clone())
            .child(self.download_dialog.clone())
            .child(self.voice.clone())
            .child(self.why.clone())
            .child(self.report.clone())
            .child(self.install.clone())
            .child(self.pairing.clone())
            .child(self.help.clone())
            .child(self.tv_window.clone())
            .child(div().absolute().top_0().left_0().child(self.pictures.clone()))
            .child(self.collaborators.clone())
            .child(div().absolute().top_0().left_0().child(self.account_menu.clone()))
            .child(div().absolute().top_0().left_0().child(self.notifications.clone()))
            .child(div().absolute().top_0().left_0().child(self.downloads_panel.clone()))
            .child(div().absolute().top_0().left_0().child(self.create.clone()))
            .children(meter)
            .children(self.render_notice(NOTICE_BOTTOM + bar, &theme, window, cx))
    }
}
