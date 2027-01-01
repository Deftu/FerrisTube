mod ad;
mod allowed;
mod ambient;
mod asked;
mod breaks;
mod caption_look;
mod captions;
mod cards;
mod channel_speed;
mod chapters;
mod chat_beside;
mod consult;
mod controls;
mod copies;
mod end_screen;
mod full_screen;
mod gestures;
mod heard;
mod jump;
mod keys;
mod live;
mod look_around;
mod menu;
mod most_replayed;
mod offline;
mod over_video;
mod page;
mod phone;
mod picture;
mod place;
mod precise;
mod preview;
mod quality;
mod remote;
mod repeat;
mod screenshot;
mod segments;
mod sleep;
mod small;
mod sound;
mod system;
mod tall;
mod times;
mod unseen;
mod up_next;
mod zoom;

use std::cell::Cell;
use std::mem::take;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_backend::devices::{Prepared, Wishes};
use ferristube_backend::{
    AdBreak, AudioWish, Backend, Breaks, Countdown, Hdr, LeftOff, LiveSource, Loaded, Qualities, Screen as Picture,
    UsualSpeed, explain, normalization,
};
use ferristube_downloads::Saved;
use ferristube_gpui_sys::{are_animations_on, request_present, shows_hdr};
use ferristube_innertube::{AudioFormat, Av1, LikeStatus, PlayState, Player as Found, Reports};
use ferristube_phone_sys::announce;
use ferristube_player::{Options, Phase, Status};
use ferristube_ui::captions::{CaptionState, Captioned};
use ferristube_ui::icons::Icon;
use ferristube_ui::motion::Transition;
use ferristube_ui::theme::Theme;
use ferristube_wasm::Decision;
use futures::future::{OptionFuture, join};
use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, SharedString, Subscription, Task, Window, WindowAppearance, px};

use self::allowed::Allowed;
use self::asked::{Asked, Hush};
pub use self::captions::caption_state;
use self::cards::Cards;
use self::chapters::Chapters;
use self::chat_beside::ChatBeside;
use self::consult::{Coming, consult};
use self::end_screen::EndScreen;
use self::full_screen::FullScreen;
use self::heard::Facts;
use self::jump::Jumps;
use self::live::{LiveLook, Slate};
use self::look_around::LookAround;
pub use self::menu::{SPEEDS, speed_label};
use self::most_replayed::MostReplayed;
use self::over_video::Pressed;
pub use self::page::picture_in;
use self::phone::Outside;
use self::picture::PictureLook;
use self::place::{Place, Screen, Spot};
use self::precise::Precise;
use self::preview::Preview;
use self::repeat::Repeat;
use self::segments::Segments;
use self::sleep::SleepTimer;
use self::times::Times;
use self::unseen::Unseen;
use self::up_next::UpNext;
use self::zoom::Zoom;
use crate::account::Deed;
use crate::destination::Destination;
use crate::drafts::Writing;
use crate::on_air::{OnAir, Source};
use crate::piece::Piece;
use crate::queue::Queue;
use crate::settings::Settings;
use crate::sheet::Menu;
use crate::tools::Tools;
use crate::touch::Finger;
use crate::user_extensions::UserExtensions;
use crate::video::Video;
use crate::watch::{Watch, WatchEvent};
use crate::wide::{bar, rail};

const TICK: Duration = Duration::from_millis(250);
const KEEP_PLACE_EVERY: Duration = Duration::from_secs(30);
const CONTROLS_STAY: Duration = Duration::from_secs(3);
// Whoever waits for less than this isn't told about it.
const PATIENCE: Duration = Duration::from_millis(300);
// A paused video still has to show the frame it was moved to.
const SETTLE: Duration = Duration::from_secs(3);
const MAX_BEFORE: usize = 50;

pub enum PlayerEvent {
    // The person picked another video, or the same one again.
    Opened,
    // It grew, shrank or went away, which decides what the back button does.
    Moved,
    Say(SharedString),
    Menu(Menu),
    Renew(Menu),
    Needs(Deed),
    Write(Box<Writing>),
    // To another page.
    Go(Destination),
}

enum Stage {
    Loading,
    Ad,
    Video,
    // A stream or premiere that hasn't started.
    Upcoming(Box<Slate>),
    Failed { message: SharedString, needs_sign_in: bool },
}

struct Content {
    found: Arc<Found>,
    screen: Arc<Picture>,
    qualities: Qualities,
    audio: AudioFormat,
    live: Option<Arc<LiveSource>>,
    // Set for one that plays from the downloads.
    saved: Option<Arc<Saved>>,
    reports: Reports,
}

// What a tick can change on screen. Comparing it avoids redrawing for nothing.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    phase: Option<Phase>,
    second: u64,
    // Where the bar is, and how far the video has loaded, in the screen's own pixels.
    pixel: u32,
    loaded: u32,
    size: (u32, u32),
    has_error: bool,
    are_controls_up: bool,
    is_slow: bool,
    has_picture: bool,
    // The badge of a stream, which also changes while the video waits.
    live: Option<LiveLook>,
}

// What the player shows of the video's page.
#[derive(Clone, Default, PartialEq)]
struct OfPage {
    rating: LikeStatus,
    channel: Option<SharedString>,
    has_previous: bool,
    has_next: bool,
    // Comments or a chat, and whether it's the chat.
    has_talk: bool,
    has_chat: bool,
    // Also one that has comments beside it.
    has_open_chat: bool,
}

// One video, from the moment it was picked until it's closed.
pub struct Player {
    countdown: Countdown,
    backend: Backend,
    video: Option<Rc<Video>>,
    // The ones that played before it, the newest last.
    before: Vec<Rc<Video>>,
    queue: Entity<Queue>,
    watch: Entity<Watch>,
    // What a computer hands over, once it has loaded here.
    prepared: Option<(String, Prepared)>,
    wishes: Wishes,
    of_page: OfPage,
    // The video with all that lies on it. It stays as it was drawn while only the page below it changes.
    over: Entity<Piece<Self>>,
    // Where it was drawn.
    spot: Option<Spot>,
    start: f64,
    stage: Stage,
    content: Option<Content>,
    ads: AdBreak,
    breaks: Breaks,
    left_off: LeftOff,
    // From the first one on, the thumbnail isn't needed.
    has_picture: bool,
    // Whoever opened the video.
    place_owner: Arc<str>,
    kept_at: Instant,
    // Paused before there was anything to pause.
    is_held_back: bool,
    // Playing when it was put aside or when the app went to the background.
    goes_on: bool,
    is_visible: bool,
    // What the page was told last: whether it shows, whether the video is live, and whether the chat is beside that.
    page_seen: (bool, bool, bool),
    has_ended: bool,
    // From the end of a video until the next one begins to load.
    is_going_on: bool,
    // Videos that YouTube refused, one right after the other.
    skips: usize,
    // What to say about the last of them, if its page doesn't lead any further.
    refused: Option<(SharedString, bool)>,
    // What extensions have a say in, and what they may hear. Nothing of it is used without one.
    coming: Coming,
    asked: Asked,
    hush: Hush,
    facts: Option<Facts>,
    repeat: Repeat,
    look: PictureLook,
    speed: f64,
    usual_speed: UsualSpeed,
    // In percent, from 100 on.
    boost: u32,
    sleep: SleepTimer,
    up_next: UpNext,
    end_screen: EndScreen,
    cards: Cards,
    pressed: Option<Pressed>,
    // When the newest of what lies over the video came.
    came_over: Option<Instant>,
    captions: CaptionState,
    // The id of the audio track that was picked by hand.
    picked_audio: Option<Arc<str>>,
    chapters: Chapters,
    segments: Segments,
    outside: Outside,
    allowed: Allowed,
    unseen: Unseen,
    hdr: Hdr,
    rows: u32,
    // The player is dark in both themes.
    dark: Theme,
    place: Place,
    full: FullScreen,
    chat: ChatBeside,
    jumps: Jumps,
    zoom: Zoom,
    around: LookAround,
    preview: Preview,
    replays: MostReplayed,
    precise: Precise,
    // The one that is being saved.
    shot: Option<Task<()>>,
    page: Finger,
    small: Finger,
    // Whether two fingers are on the small player.
    small_pinch: Rc<Cell<bool>>,
    bar: Finger,
    // How much of the bar shows that a finger holds it.
    grip: Transition,
    // Where the finger on the progress bar is, in the video's own time.
    sought: Option<f64>,
    // Where it came down.
    bar_start: f64,
    // Where the video was then, and whether the finger has been elsewhere and is back there.
    bar_from: f64,
    has_left: bool,
    is_back: bool,
    // How wide the bar is, in the screen's own pixels.
    bar_pixels: f64,
    // Around the bar, where the system leaves every finger to the app.
    kept: Option<[i32; 4]>,
    press: Option<Task<()>>,
    // What the button in the middle shows, what it showed before, and how far one has turned into the other.
    play_icons: (Icon, Icon),
    turned: Transition,
    // Since when there has been nothing to play.
    waits_since: Option<Instant>,
    controls: Transition,
    controls_until: Option<Instant>,
    // Whether what they need was drawn already, on the page and in full screen, and whether that's done with this frame.
    are_prepared: [bool; 2],
    prepares: bool,
    times: Times,
    air: Entity<OnAir>,
    shown: Option<Shown>,
    settle_until: Instant,
    is_frame_scheduled: bool,
    load: Option<Task<()>>,
    audio_load: Option<Task<()>>,
    ticker: Option<Task<()>>,
    _subscriptions: [Subscription; 7],
}

impl EventEmitter<PlayerEvent> for Player {}

impl Player {
    pub fn new(air: Entity<OnAir>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let watch = cx.new(Watch::new);
        let subscriptions = [
            cx.observe_window_visibility(window, |this, visibility, _, cx| {
                this.on_visible(visibility.is_visible(), cx);
            }),
            cx.subscribe(&watch, Self::on_page),
            cx.subscribe(&air, Self::on_pressed),
            cx.on_release(|this, _| this.stop()),
            cx.observe_global::<Tools>(|this, cx| {
                this.load_segments(cx);
                cx.notify();
            }),
            Tools::redraw_with_brandings(cx),
            cx.observe_global::<Settings>(Self::follow_settings),
        ];
        cx.observe(&watch, |this, _, cx| this.look_at_page(cx)).detach();
        let queue = cx.new(|_| Queue::default());
        cx.observe(&queue, |this, _, cx| this.look_at_page(cx)).detach();
        // Autoplay and the like can also be changed elsewhere.
        cx.observe_global::<Settings>(|_, cx| cx.notify()).detach();
        let (extensions, player) = (UserExtensions::of(cx), cx.entity());
        cx.subscribe(&extensions, |this, _, event, cx| this.on_extensions(event, cx)).detach();
        cx.observe(&extensions, |this, _, cx| {
            if this.facts.is_none() {
                this.learn_for_extensions(cx);
            }
        })
        .detach();
        // Not before the player is there to be read.
        cx.defer(move |cx| extensions.update(cx, |extensions, cx| extensions.follow(&player, cx)));
        cx.set_reduce_motion(!are_animations_on());
        let now = Instant::now();
        let is_hdr = shows_hdr(window);
        Self {
            backend: cx.global::<Backend>().clone(),
            video: None,
            before: Vec::new(),
            queue,
            watch,
            prepared: None,
            wishes: Wishes::default(),
            of_page: OfPage::default(),
            over: Piece::new(Self::render_over, cx),
            spot: None,
            start: 0.0,
            stage: Stage::Loading,
            content: None,
            ads: AdBreak::default(),
            breaks: Breaks::default(),
            left_off: LeftOff::beside(&Settings::file(cx), cx),
            has_picture: false,
            place_owner: Arc::default(),
            kept_at: now,
            is_held_back: false,
            goes_on: false,
            is_visible: true,
            page_seen: (false, false, false),
            has_ended: false,
            is_going_on: false,
            skips: 0,
            refused: None,
            coming: Coming::default(),
            asked: Asked::default(),
            hush: Hush::default(),
            facts: None,
            repeat: Repeat::default(),
            look: PictureLook::default(),
            speed: 1.0,
            usual_speed: UsualSpeed::default(),
            boost: 100,
            sleep: SleepTimer::default(),
            up_next: UpNext::default(),
            end_screen: EndScreen::default(),
            cards: Cards::default(),
            pressed: None,
            came_over: None,
            captions: caption_state(cx),
            picked_audio: None,
            chapters: Chapters::default(),
            segments: Segments::default(),
            outside: Outside::new(&air, cx),
            allowed: Allowed::new(cx),
            unseen: Unseen::default(),
            hdr: Hdr::new(is_hdr, is_hdr),
            rows: 720,
            dark: Theme::new(WindowAppearance::Dark, cx),
            place: Place::new(),
            full: FullScreen::default(),
            chat: ChatBeside::default(),
            jumps: Jumps::default(),
            zoom: Zoom::default(),
            around: LookAround::default(),
            preview: Preview::default(),
            replays: MostReplayed::default(),
            precise: Precise::default(),
            shot: None,
            page: Finger::default(),
            small: Finger::default(),
            small_pinch: Rc::default(),
            bar: Finger::default(),
            grip: Transition::at(0.0),
            sought: None,
            bar_start: 0.0,
            bar_from: 0.0,
            has_left: false,
            is_back: false,
            bar_pixels: 0.0,
            kept: None,
            press: None,
            play_icons: (Icon::Pause, Icon::Pause),
            turned: Transition::at(1.0),
            waits_since: None,
            countdown: Countdown::default(),
            controls: Transition::at(0.0),
            controls_until: None,
            are_prepared: [false; 2],
            prepares: false,
            times: Times::default(),
            air,
            shown: None,
            settle_until: now,
            is_frame_scheduled: false,
            load: None,
            audio_load: None,
            ticker: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn open(&mut self, video: Rc<Video>, start: f64, cx: &mut Context<Self>) {
        let is_there = self.video.is_some() && !self.place.is_gone();
        let is_part = |open: &Video| video.playlist.is_none() || video.playlist == open.playlist;
        let is_same = is_there
            && self
                .video
                .as_ref()
                .is_some_and(|open| open.id == video.id && is_part(open) && (!video.is_download || self.is_saved()));
        self.place.open(is_there, cx);
        if !is_there {
            self.watch.update(cx, |watch, cx| watch.make_room(px(0.0), cx));
        }
        if is_same && !matches!(self.stage, Stage::Failed { .. }) {
            if start > 0.0 {
                self.seek(start, cx);
            }
            // The video goes on, and only its page comes again.
            if video.comment.is_some() {
                self.watch.update(cx, |watch, cx| watch.open(&video, cx));
            }
            self.resume(cx);
        } else {
            if let Some(last) = self.video.take().filter(|_| is_there && !is_same) {
                self.remember(last);
            } else if !is_there {
                self.before.clear();
            }
            self.show_video(video, start, cx);
        }
        cx.emit(PlayerEvent::Opened);
        cx.emit(PlayerEvent::Moved);
        cx.notify();
    }

    fn remember(&mut self, video: Rc<Video>) {
        self.before.push(video);
        let extra = self.before.len().saturating_sub(MAX_BEFORE);
        self.before.drain(..extra);
    }

    fn show_video(&mut self, video: Rc<Video>, start: f64, cx: &mut Context<Self>) {
        self.picked_audio = None;
        self.allowed.picked = None;
        self.repeat = Repeat::default();
        self.stop_zoom();
        self.boost = 100;
        self.reset_picture(cx);
        self.start_speed(cx);
        self.wishes = Wishes::default();
        self.facts = None;
        self.coming.on_open();
        self.queue.update(cx, |queue, cx| queue.on_open(&video, cx));
        self.watch.update(cx, |watch, cx| watch.open(&video, cx));
        self.video = Some(video);
        self.start = start;
        self.load(cx);
    }

    // What the video's page says and offers is somebody else's now, and they may see what the last one couldn't.
    pub fn follow_account(&mut self, cx: &mut Context<Self>) {
        let Some(video) = self.video.clone().filter(|_| !self.place.is_gone()) else { return };
        self.watch.update(cx, |watch, cx| watch.open(&video, cx));
        if matches!(self.stage, Stage::Failed { .. } | Stage::Upcoming(_)) {
            self.load(cx);
        }
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        let in_playlist = self.watch.read(cx).course().and_then(|course| course.previous.clone());
        let in_queue = self.queue.read(cx).previous();
        if let Some(video) = in_queue.or(in_playlist).or_else(|| self.before.pop()) {
            self.show_video(video, 0.0, cx);
        }
    }

    fn has_previous(&self, cx: &Context<Self>) -> bool {
        !self.before.is_empty()
            || self.queue.read(cx).previous().is_some()
            || self.watch.read(cx).course().is_some_and(|course| course.previous.is_some())
    }

    fn audio_wish(&self, cx: &App) -> AudioWish {
        AudioWish {
            taste: cx.global::<Settings>().taste(),
            prefers_original: cx.global::<Settings>().playback.prefers_original_audio,
            track: self.picked_audio.clone(),
        }
    }

    // Whether music starts at the beginning while other videos go on where they were left.
    fn restarts_music(cx: &App) -> bool {
        let settings = cx.global::<Settings>();
        settings.resumes && !settings.playback.continues_music
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(video) = self.video.clone() else { return };
        if video.facts.is_music {
            self.left_off.learn(&video.id, true);
        }
        let is_expected = self.coming.take_expected();
        self.stop();
        self.stage = Stage::Loading;
        self.has_picture = false;
        self.controls = Transition::at(0.0);
        self.controls_until = None;
        if self.plays_download(cx) {
            self.load_saved(cx);
            return self.wake(cx);
        }
        let rows = self.allowed_rows(cx);
        let (youtube, id, hdr) = (self.backend.youtube.clone(), video.id.clone(), self.hdr);
        let audio = self.audio_wish(cx);
        let left_off = (self.start <= 0.0 && Self::restarts_music(cx)).then(|| self.left_off.clone());
        let prepared = self.prepared.take().filter(|(prepared, _)| **prepared == *id).map(|(_, prepared)| prepared);
        let load = self.backend.run(async move {
            match prepared {
                Some(prepared) => Ok(prepared),
                None => {
                    let loaded = Loaded::load(&youtube, &id, rows, hdr, Av1::Auto, &audio).await?;
                    Ok(Prepared { loaded, screen: None })
                }
            }
        });
        self.load = Some(cx.spawn(async move |this, cx| {
            let loaded = match load.await {
                Ok(prepared) => {
                    let executor = cx.background_executor().clone();
                    let kind = left_off.map(|left_off| left_off.settle(&prepared.loaded.player, executor));
                    Ok(join(consult(&this, prepared, is_expected, cx), OptionFuture::from(kind)).await.0)
                }
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = loaded.and_then(|loaded| this.follow(loaded, is_expected, cx))
                    && !this.load_saved_instead(&error, cx)
                    && !this.skip_refused(&error, cx)
                {
                    let (message, needs_sign_in) = explain(&error, this.backend.youtube.account().is_signed_in());
                    this.stage = Stage::Failed { message, needs_sign_in };
                    this.await_start(&error, cx);
                }
                this.wake(cx);
            });
        }));
        self.wake(cx);
    }

    fn begin(&mut self, prepared: Prepared, decision: &Decision, cx: &mut Context<Self>) -> Result<()> {
        let Prepared { loaded, screen } = prepared;
        let found = &loaded.player;
        self.place_owner = self.left_off.owner();
        self.hush.video = decision.is_muted;
        // A link with a time knows better.
        if let Some(start) = decision.start.filter(|_| self.start <= 0.0 && found.live.is_none()) {
            self.start = start;
        } else if self.start <= 0.0 && found.live.is_none() && self.goes_on_from_place(&found.video_id, cx) {
            self.start = self.left_off.start(&found.video_id, found.duration, found.left_at);
        }
        if found.is_live() {
            self.speed = 1.0;
        }
        let options = Options {
            start: self.start,
            playing: found.ads.is_empty() && !self.is_held_back,
            gain: self.loudness(decision.is_muted) * normalization(loaded.audio.loudness_db),
            speed: self.speed,
        };
        let screen = match screen {
            Some(screen) => {
                screen.playback.set_speed(options.speed);
                if decision.is_muted {
                    screen.playback.set_gain(options.gain);
                }
                screen
            }
            None => loaded.open(&self.backend, &options, None)?,
        };
        self.queue.update(cx, |queue, _| queue.on_loaded());
        self.skips = 0;
        let found = Arc::new(loaded.player);
        self.ads = AdBreak::new(found.ads.clone());
        self.breaks = Breaks::new(&found, self.start);
        self.coming.on_start();
        self.consult_about_breaks(cx);
        self.kept_at = Instant::now();
        self.end_screen = EndScreen::new(&found);
        // A link from another app comes without a title.
        if let Some(video) = self.video.as_mut().filter(|video| video.title.is_empty()) {
            Rc::make_mut(video).title = found.title.clone().into();
        }
        self.content = Some(Content {
            reports: Reports::new(&found),
            qualities: Qualities::new(loaded.video, self.hdr.offered(&found)),
            found,
            screen,
            audio: loaded.audio,
            live: loaded.live,
            saved: None,
        });
        self.start_quality(cx);
        self.turn_with_video();
        self.mark_bar();
        self.load_segments(cx);
        self.grant_quality(cx);
        self.start_wanted_part(cx);
        self.next_ad(cx);
        Ok(())
    }

    fn goes_on_from_place(&self, id: &str, cx: &App) -> bool {
        cx.global::<Settings>().resumes && !(Self::restarts_music(cx) && self.left_off.is_music(id) == Some(true))
    }

    // Ends what plays, and keeps where the player is.
    fn stop(&mut self) {
        self.countdown = Countdown::default();
        self.keep_place();
        if let Some(mut content) = self.content.take() {
            // The window's last picture can keep the playback alive.
            content.screen.playback.stop();
            if let Some(report) = content.reports.finish() {
                let youtube = self.backend.youtube.clone();
                self.backend.finish(async move { youtube.report(report).await });
            }
        }
        self.ads.stop();
        self.ads = AdBreak::default();
        self.breaks = Breaks::default();
        self.segments = Segments::default();
        self.unseen.arrive();
        self.captions.clear();
        self.up_next = UpNext::default();
        self.end_screen = EndScreen::default();
        self.cards = Cards::default();
        self.pressed = None;
        self.jumps = Jumps::default();
        self.around.rest();
        self.load = None;
        self.audio_load = None;
        self.is_held_back = false;
        self.goes_on = false;
        self.has_ended = false;
        self.is_going_on = false;
        self.refused = None;
        self.coming.forget_video();
        self.asked.forget_video();
        self.hush = Hush::default();
        self.sought = None;
        self.precise.stop();
        self.replays.stop();
        self.grip = Transition::at(0.0);
        self.shown = None;
        self.times = Times::default();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.stop();
        self.before.clear();
        self.air.update(cx, |air, cx| air.clear(Source::Video, cx));
        self.place.close(cx);
        self.prepare_to_leave(cx);
        cx.emit(PlayerEvent::Moved);
        cx.notify();
    }

    fn keep_place(&mut self) {
        self.kept_at = Instant::now();
        let Some(content) = self.content.as_ref().filter(|content| content.live.is_none()) else { return };
        let (found, position) = (&content.found, content.screen.playback.position());
        self.left_off.keep(&self.place_owner, &found.video_id, position, found.duration, &self.backend);
    }

    pub fn is_there(&self) -> bool {
        self.video.is_some() && !self.place.is_gone()
    }

    pub fn is_whole(&self) -> bool {
        self.video.is_some() && !self.place.is_gone() && self.place.is_whole()
    }

    // With nothing to follow.
    pub fn is_over(&self) -> bool {
        self.has_ended && !self.is_counting_down()
    }

    pub fn watch(&self) -> &Entity<Watch> {
        &self.watch
    }

    // For the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        self.place.lean(share);
        cx.notify();
    }

    pub fn shrink(&mut self, cx: &mut Context<Self>) {
        self.set_whole(false, cx);
    }

    pub fn grow(&mut self, cx: &mut Context<Self>) {
        self.set_whole(true, cx);
    }

    fn set_whole(&mut self, is_whole: bool, cx: &mut Context<Self>) {
        self.leave_precise(cx);
        self.place.show(is_whole, cx);
        self.stop_zoom();
        self.controls_until = None;
        cx.emit(PlayerEvent::Moved);
        cx.notify();
    }

    fn on_page(&mut self, _: Entity<Watch>, event: &WatchEvent, cx: &mut Context<Self>) {
        match event {
            WatchEvent::Loaded => self.learn(cx),
            WatchEvent::Open { video, start } => self.open(video.clone(), *start, cx),
            WatchEvent::Seek(position) => {
                self.leave_precise(cx);
                self.seek(*position, cx);
            }
            WatchEvent::Repeat(start) => {
                self.leave_precise(cx);
                self.toggle_chapter(*start, cx);
            }
            WatchEvent::Say(text) => cx.emit(PlayerEvent::Say(text.clone())),
            WatchEvent::Menu(menu) => cx.emit(PlayerEvent::Menu(menu.clone())),
            WatchEvent::Renew(menu) => cx.emit(PlayerEvent::Renew(menu.clone())),
            WatchEvent::Needs(deed) => cx.emit(PlayerEvent::Needs(*deed)),
            WatchEvent::Write(writing) => cx.emit(PlayerEvent::Write(writing.clone())),
            WatchEvent::Go(page) => cx.emit(PlayerEvent::Go(page.clone())),
            WatchEvent::PanelMoved => {
                self.tell_chat(cx);
                cx.emit(PlayerEvent::Moved);
            }
        }
    }

    // In full screen, the page isn't there to have the player drawn again with it.
    fn look_at_page(&mut self, cx: &mut Context<Self>) {
        self.pass_refused(cx);
        let watch = self.watch.read(cx);
        let has_chat = watch.has_chat_instead(cx);
        let now = OfPage {
            has_talk: has_chat || watch.has_comment_card(cx),
            has_chat,
            has_open_chat: watch.has_open_chat(cx),
            rating: watch.rating(),
            channel: watch.channel().map(|(_, name)| name.clone()),
            has_previous: self.has_previous(cx),
            has_next: self.has_next(cx),
        };
        if self.of_page != now {
            self.of_page = now;
            cx.notify();
        }
    }

    // What only the video's page knows.
    fn learn(&mut self, cx: &mut Context<Self>) {
        let watch = self.watch.read(cx);
        self.chapters = Chapters::new(watch.chapters());
        self.replays.graph = watch.replays().cloned();
        if let (Some(title), Some(video)) = (watch.title(), self.video.as_mut()) {
            Rc::make_mut(video).title = title;
        }
        self.learn_for_extensions(cx);
        self.follow_channel_speed(cx);
        self.mark_bar();
        self.tell_time();
        cx.notify();
    }

    fn screen(&self) -> Option<&Arc<Picture>> {
        match self.stage {
            Stage::Ad => self.ads.current.as_ref()?.screen.as_ref(),
            Stage::Video => self.content.as_ref().map(|content| &content.screen),
            Stage::Loading | Stage::Upcoming(_) | Stage::Failed { .. } => None,
        }
    }

    // The video's own picture stays until an ad has one.
    fn picture(&self) -> Option<&Arc<Picture>> {
        self.screen().or(self.content.as_ref().map(|content| &content.screen))
    }

    fn status(&self) -> Option<Status> {
        self.screen().map(|screen| screen.playback.status())
    }

    pub fn is_playing(&self) -> bool {
        self.status().is_some_and(|status| matches!(status.phase, Phase::Playing | Phase::Buffering))
    }

    fn duration(&self) -> f64 {
        let known = self.content.as_ref().map_or(0.0, |content| content.found.duration);
        self.status().map(|status| status.duration).filter(|duration| *duration > 0.0).unwrap_or(known)
    }

    fn set_playing(&mut self, is_playing: bool, cx: &mut Context<Self>) {
        self.asked.on_press();
        self.start_or_pause(is_playing, cx);
    }

    // Without the person.
    fn start_or_pause(&mut self, is_playing: bool, cx: &mut Context<Self>) {
        self.goes_on = false;
        self.is_held_back = !is_playing;
        let Some((screen, phase)) = self.screen().map(|screen| (screen.clone(), screen.playback.status().phase)) else {
            cx.notify();
            return;
        };
        match (is_playing, phase) {
            (true, Phase::Ended) if !matches!(self.stage, Stage::Ad) => {
                self.leave_end();
                screen.playback.seek(0.0);
                screen.playback.play();
            }
            (true, _) => screen.playback.play(),
            (false, _) => screen.playback.pause(),
        }
        self.wake(cx);
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        let is_playing = if self.screen().is_some() { self.is_playing() } else { !self.is_held_back };
        self.set_playing(!is_playing, cx);
        self.show_controls(cx);
    }

    fn seek(&mut self, position: f64, cx: &mut Context<Self>) {
        self.asked.on_press();
        self.move_to(position, cx);
    }

    // Without the person.
    fn move_to(&mut self, position: f64, cx: &mut Context<Self>) {
        let span = self.span();
        if let (Stage::Video, Some(content)) = (&self.stage, &self.content) {
            let position = position.clamp(span.start, span.end);
            content.screen.playback.seek(position);
            self.on_jump(position, cx);
        }
    }

    fn on_jump(&mut self, position: f64, cx: &mut Context<Self>) {
        let end = self.span().end;
        self.breaks.on_seek(position);
        if self.repeat.chapter.take_if(|chapter| chapter.is_left_at(position)).is_some() {
            self.mark_bar();
            self.tell_repeated(cx);
        }
        if position < end {
            self.leave_end();
        }
        self.tell_again(cx);
        self.wake(cx);
    }

    fn leave_end(&mut self) {
        self.has_ended = false;
        self.up_next = UpNext::default();
    }

    // Until the person comes back.
    fn rest(&mut self, cx: &mut Context<Self>) {
        let is_playing = self.is_playing() || (self.screen().is_none() && !self.is_held_back);
        if self.video.is_some() && is_playing && !self.place.is_gone() {
            self.set_playing(false, cx);
            self.goes_on = true;
        }
    }

    fn resume(&mut self, cx: &mut Context<Self>) {
        if take(&mut self.goes_on) {
            self.set_playing(true, cx);
        }
    }

    fn on_visible(&mut self, is_visible: bool, cx: &mut Context<Self>) {
        // The window may never bring the frame it was asked for before.
        self.is_frame_scheduled = false;
        self.is_visible = is_visible;
        self.unseen.look(is_visible);
        self.follow_page(cx);
        self.follow_slate(cx);
        if is_visible {
            // The person can have changed it in the system's settings meanwhile.
            cx.set_reduce_motion(!are_animations_on());
            // Like on YouTube, it waits for the person to go on.
            self.goes_on = false;
            self.prepare_to_leave(cx);
            if self.follow_sight(cx) {
                self.wake(cx);
            }
            cx.notify();
        } else {
            // The system can end the app at any time from here on.
            self.keep_place();
            self.around.rest();
            self.up_next = UpNext::default();
            self.leave(cx);
        }
    }

    // Keeps the picture and the controls up to date until nothing changes any more.
    fn wake(&mut self, cx: &mut Context<Self>) {
        self.settle_until = Instant::now() + SETTLE;
        if self.ticker.is_none() {
            self.ticker = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    if !this.update(cx, Self::tick).unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
        cx.notify();
    }

    fn is_idle(&self) -> bool {
        if Instant::now() <= self.settle_until || self.controls_until.is_some_and(|until| Instant::now() <= until) {
            return false;
        }
        if matches!(self.stage, Stage::Ad) {
            return false;
        }
        if self.content.as_ref().is_some_and(|content| content.qualities.opened.is_some()) {
            return false;
        }
        match (self.screen(), self.status()) {
            (Some(screen), Some(status)) => {
                let is_loading = status.error.is_none() && screen.playback.is_picture_pending();
                matches!(status.phase, Phase::Paused | Phase::Ended) && !is_loading
            }
            _ => true,
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let status = self.status();
        if matches!(self.stage, Stage::Ad) {
            self.tick_ad(status.as_ref(), cx);
        } else if let Some(status) = &status {
            self.tick_video(status, cx);
        }
        self.has_picture |= self
            .screen()
            .filter(|_| !self.unseen.is_dropped)
            .is_some_and(|screen| screen.playback.stats().width > 0 && !screen.playback.is_picture_pending());
        self.scrub(false);
        self.tell_system(cx);
        self.tell_chat(cx);
        self.prepare_to_leave(cx);
        let is_counted = self.countdown.follow(self.start_of_wait(status.as_ref()));
        if is_counted && self.countdown.is_on() && self.countdown.text == self.countdown.said {
            announce(&self.countdown.said);
        }
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "no video is that long")]
        let shown = Shown {
            phase: status.as_ref().map(|status| status.phase),
            second: status.as_ref().map_or(0, |status| status.position.max(0.0) as u64),
            pixel: status.as_ref().map_or(0, |status| self.pixel_at(status, status.position)),
            loaded: status.as_ref().map_or(0, |status| self.pixel_at(status, status.buffered)),
            size: self.picture().map_or((0, 0), |screen| {
                let stats = screen.playback.stats();
                (stats.width, stats.height)
            }),
            has_error: status.is_some_and(|status| status.error.is_some()),
            are_controls_up: self.are_controls_up(),
            is_slow: self.is_slow(),
            has_picture: self.has_picture,
            live: self.live_look(),
        };
        if is_counted || self.shown != Some(shown) {
            self.shown = Some(shown);
            self.tell_time();
            cx.notify();
        }
        let is_idle = self.is_idle() && !(self.is_visible && self.unseen.is_dropped);
        if is_idle {
            self.ticker = None;
        }
        !is_idle
    }

    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a screen isn't that wide")]
    fn pixel_at(&self, status: &Status, position: f64) -> u32 {
        (position / status.duration.max(1.0) * self.bar_pixels).clamp(0.0, 1e6) as u32
    }

    fn tick_video(&mut self, status: &Status, cx: &mut Context<Self>) {
        if status.error.is_some() {
            self.retry_plainly(cx);
        }
        self.report(status);
        if self.facts.is_some() {
            UserExtensions::get(cx).pass(status.position);
        }
        if self.repeats_part() {
            // Its end can be the video's.
            self.pass_repeat(cx);
        } else if status.phase == Phase::Ended && self.sought.is_none() {
            if !self.pass_last_break(status.position, cx) {
                self.on_end(cx);
            }
            if matches!(self.stage, Stage::Ad) {
                return;
            }
        }
        if status.phase == Phase::Playing && self.kept_at.elapsed() >= KEEP_PLACE_EVERY {
            self.keep_place();
        }
        self.pass_breaks(cx);
        self.pass_segments(cx);
        self.pass_repeat(cx);
        self.pass_over_video(cx);
        self.tick_quality(cx);
    }

    // When the video can start that the person is waiting for.
    fn start_of_wait(&self, status: Option<&Status>) -> Option<Instant> {
        let is_waiting = matches!(self.stage, Stage::Video)
            && status.is_some_and(|status| status.phase == Phase::Buffering && status.error.is_none());
        let content = self.content.as_ref().filter(|_| is_waiting)?;
        content.found.available_at.filter(|_| content.screen.playback.stats().shown == 0)
    }

    // It has waited long enough for a sign of that.
    fn is_slow(&self) -> bool {
        self.waits_since.is_some_and(|since| since.elapsed() >= PATIENCE)
    }

    fn on_end(&mut self, cx: &mut Context<Self>) {
        if self.has_ended {
            return;
        }
        let repeats = self.repeat.whole || self.watch.read(cx).repeats_video();
        if repeats && !self.is_live() && !self.sleeps_at_end() {
            self.start_or_pause(true, cx);
            return;
        }
        self.has_ended = true;
        if self.opens_end_card(cx) {
            return;
        }
        self.show_controls(cx);
        if self.falls_asleep_at_end(cx) {
            return;
        }
        if self.goes_on_by_itself(cx) {
            self.is_going_on = true;
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, Self::play_next);
            });
        } else {
            self.announce_next(cx);
        }
    }

    fn report(&mut self, status: &Status) {
        let state = match status.phase {
            Phase::Playing => PlayState::Playing,
            Phase::Ended => PlayState::Ended,
            Phase::Paused | Phase::Buffering => PlayState::Paused,
        };
        let rate = self.rate();
        let Some(content) = &mut self.content else { return };
        for report in content.reports.update(status.position, rate, state) {
            let youtube = self.backend.youtube.clone();
            self.backend.forget(async move { youtube.report(report).await });
        }
    }

    // Shows new pictures without drawing any view again.
    fn schedule_frame(&mut self, window: &Window, cx: &Context<Self>) {
        if self.is_frame_scheduled || self.is_idle() {
            return;
        }
        let Some(rest) = self.screen().map(|screen| screen.playback.rest()) else { return };
        self.is_frame_scheduled = true;
        let this = cx.weak_entity();
        window.on_refresh_after(rest, move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                this.is_frame_scheduled = false;
                if this.screen().is_some_and(|screen| screen.playback.poll()) {
                    request_present(window);
                    this.show_in_small_window();
                }
                if let Some(content) = &this.content {
                    this.pass_captions(content.screen.playback.position(), cx);
                }
                this.pass_breaks(cx);
                this.pass_segments(cx);
                this.pass_repeat(cx);
                this.schedule_frame(window, cx);
            });
        });
    }

    fn are_controls_up(&self) -> bool {
        self.sought.is_some()
            || self.repeat.is_dragged()
            || self.has_ended
            || self.controls_until.is_some_and(|until| Instant::now() < until)
    }

    fn show_controls(&mut self, cx: &mut Context<Self>) {
        self.controls_until = Some(Instant::now() + CONTROLS_STAY);
        // Also while nothing plays, something has to notice when their time is over.
        self.wake(cx);
    }

    fn space(&self, window: &Window) -> Screen {
        let (size, safe) = (window.viewport_size(), window.insets().safe_area);
        let beside = self.beside(window);
        Screen {
            size,
            safe,
            left: if beside.is_some() { safe.left } else { px(0.0) },
            across: beside.map_or(size.width, |beside| beside.video),
            is_beside: beside.is_some(),
            chat: self.chat.room(),
            rail: rail(window),
            bar: bar(window),
        }
    }
}
