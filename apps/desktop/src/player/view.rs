use std::mem::{replace, take};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_backend::devices::{Prepared, Wishes};
use ferristube_backend::{
    AdBreak, Breaks, ChapterLoop, Countdown, Hdr, LiveSource, Loaded, Qualities, Quality, Rows, Screen, SectionLoop,
    Settled, UsualSpeed, Word, explain, normalization, video_track, word,
};
use ferristube_gpui_sys::{MovesWindow, paint_filtered_video, request_present};
use ferristube_innertube::{AdEvent, AudioFormat, BreakPlace, PlayState, Player, Refused, Reports};
use ferristube_player::{Options, Phase, Stats, Status};
use ferristube_tidy::Part;
use ferristube_ui::captions::{CaptionState, Captioned};
use ferristube_wasm::Decision;
use futures::future::{OptionFuture, join};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Corners, Direction, EventEmitter, FocusHandle, HoverListenerMode,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, SharedString, Size,
    Subscription, Task, Window, WindowAppearance, WindowId, canvas, div, px, rgb, size,
};
use log::Level;

use super::ad_reasons::AdReasons;
use super::ambient::{GlowState, Place, is_light};
use super::asked::{Asked, Hush};
use super::cards_button::CardsButton;
use super::consult::{Coming, consult};
use super::cover::Cover;
use super::devices::DevicePick;
use super::end_screen::EndScreen;
use super::facts::Facts;
use super::feedback::Feedback;
use super::hold::{Hold, Trigger};
use super::layout::{BACKDROP, Layout};
use super::live_state::LiveLook;
use super::look_around::LookAround;
use super::menu::Menu;
use super::notes::Notes;
use super::offline::Offline;
use super::on_video::OnVideo;
use super::paid_promotion::Promotion;
use super::picture::PictureLook;
use super::pip::PipState;
use super::premiere::Slate;
use super::preview::Preview;
use super::progress::Progress;
use super::screenshot_card::Shots;
use super::segments::{Prompt, SegmentMarks};
use super::sleep::SleepTimer;
use super::still::{ShownOn, Watched};
use super::theater::is_theater;
use super::volume::VolumePanel;
use super::warned::Warned;
use super::watermark::Mark;
use super::zoom::{Look, Spot, Zoom};
use crate::backend::{Backend, unless_offline};
use crate::browser::open_in_browser;
use crate::devices::TvSearch;
use crate::discord::Moment;
use crate::extensions::{Extensions, hides};
use crate::icons::Icon;
use crate::left_off::{LeftOff, left_off};
use crate::motion::{APPEAR, Transition, VANISH};
use crate::settings::Settings;
use crate::theme::{BRAND, Theme, black, white};
use crate::user_extensions::{UserExtensionEvent, UserExtensions};

const TICK: Duration = Duration::from_millis(250);
const KEEP_PLACE_EVERY: Duration = Duration::from_secs(30);
const CONTROLS_TIMEOUT: Duration = Duration::from_secs(3);
const SHOW_TIME: Duration = Duration::from_millis(250);
const HIDE_TIME: Duration = Duration::from_millis(100);
// How long a click waits for a second one, which toggles full screen instead.
const CLICK_TIME: Duration = Duration::from_millis(200);
// A paused video still has to show the frame it was moved to, or a new quality.
const SETTLE: Duration = Duration::from_secs(3);
// A smaller player has less room for a message.
const TINY: f32 = 320.0;
pub(super) const CORNER_RADIUS: f32 = 12.0;

pub enum PlayerEvent {
    TheaterToggled,
    Notice(SharedString),
    // The video is over, and isn't about to start again.
    Ended,
    Replayed,
    Next,
    Previous,
    Loaded,
    // A download plays, or can't be played.
    // YouTube doesn't let anyone watch it here.
    Refused,
    // An extension wants to go on without it.
    PassedOver,
    // An extension wants the video with this id in its place.
    Instead(String),
    FocusSearch,
    Miniplayer,
    PictureInPicture,
    Expand,
    Close,
    SignIn,
    Devices(DevicePick),
}

pub enum Stage {
    Idle,
    Loading,
    Ad,
    Video,
    // A stream or premiere that hasn't started.
    Upcoming(Box<Slate>),
    // YouTube warns of what is in it, and the person has to agree first.
    Warned(Warned),
    Failed { message: SharedString, needs_sign_in: bool },
}

// Where the video shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Page,
    Mini,
    // A window of its own.
    Pip(WindowId),
}

pub struct Content {
    pub player: Arc<Player>,
    pub screen: Arc<Screen>,
    pub qualities: Qualities,
    pub audio: AudioFormat,
    // Set while a live stream plays, or one that has just ended.
    pub live: Option<Arc<LiveSource>>,
    pub(super) reports: Reports,
}

// What a tick can change on screen. Comparing it avoids redrawing for nothing.
#[derive(PartialEq)]
struct Shown {
    phase: Option<Phase>,
    // Quarter seconds, as often as the progress bar moves.
    position: i64,
    has_error: bool,
    are_controls_visible: bool,
    prompt: Option<Prompt>,
    end_cards: u32,
    has_reported_end: bool,
    live: Option<LiveLook>,
    is_watermark_due: bool,
    is_promotion_due: bool,
    teaser: Option<usize>,
}

pub struct PlayerView {
    pub(super) countdown: Countdown,
    pub(super) backend: Backend,
    pub focus: FocusHandle,
    pub(super) stage: Stage,
    pub(super) content: Option<Content>,
    pub(super) ads: AdBreak,
    pub(super) ad_reasons: AdReasons,
    pub(super) video_id: Option<String>,
    pub(super) start: f64,
    pub(super) wishes: Wishes,
    // What another device hands over, once it has loaded here.
    pub(super) prepared: Option<(String, Prepared)>,
    pub(super) left_off: LeftOff,
    keeps_place: bool,
    // Whoever opened the video.
    place_owner: Arc<str>,
    // When the place in the video was last kept.
    kept_at: Instant,
    pub(super) speed: f64,
    pub(super) usual_speed: UsualSpeed,
    pub(super) is_speed_dragged: bool,
    pub(super) menu: Option<Menu>,
    pub(super) menu_scroll: ScrollHandle,
    pub(super) context_menu: Option<Point<Pixels>>,
    // In the video, for the menu of the progress bar.
    pub(super) context_time: Option<f64>,
    // The entry picked with the arrow keys.
    pub(super) context_choice: Option<usize>,
    // The press that closed a menu mustn't pause the video too.
    pub(super) menu_closed_at: Option<Point<Pixels>>,
    pub(super) are_stats_open: bool,
    pub(super) shows_time_left: bool,
    pub(super) is_looping: bool,
    // The chapter that repeats.
    pub(super) chapter_loop: Option<ChapterLoop>,
    pub(super) section: SectionLoop,
    // The volume in percent, from 100 on, for a video that is too quiet at that.
    pub(super) boost: i32,
    pub(super) picture: PictureLook,
    pub(super) sleep: SleepTimer,
    pub(super) notes: Notes,
    pub(super) watermark: Option<Mark>,
    pub(super) hides_graph: bool,
    pub(super) promotion: Option<Promotion>,
    pub(super) cards: CardsButton,
    pub(super) on_video: OnVideo,
    pub(super) shown_on: ShownOn,
    pub(super) shots: Shots,
    // Paused before there was anything to pause.
    pub(super) is_held_back: bool,
    pub(super) shape: Shape,
    pub(super) pip: PipState,
    // Whether the playlist has a video before this one.
    pub has_previous: bool,
    pub(super) facts: Facts,
    pub(super) breaks: Breaks,
    pub(super) coming: Coming,
    pub(super) asked: Asked,
    pub(super) hush: Hush,
    pub(super) preview: Preview,
    pub(super) end_screen: EndScreen,
    // The player is dark in both themes.
    pub(super) dark: Theme,
    pub(super) volume_panel: VolumePanel,
    pub(super) progress: Progress,
    pub(super) feedback: Feedback,
    pub(super) hold: Option<Hold>,
    pub(super) around: LookAround,
    pub(super) segments: SegmentMarks,
    pub(super) captions: CaptionState,
    // The id of the audio track that was picked by hand for this video.
    pub(super) picked_audio: Option<Arc<str>>,
    // Set while a download plays.
    pub(super) offline: Option<Offline>,
    // A live stream that has nothing new to play.
    pub(super) waits_since: Option<Instant>,
    pub(super) glow: GlowState,
    pub(super) controls: Transition,
    pub(super) cover: Cover,
    pub(super) extras: Transition,
    pub(super) visible_until: Instant,
    pub(super) area: Size<Pixels>,
    pub(super) is_hovered: bool,
    mouse: Point<Pixels>,
    is_click_used: bool,
    click: Option<Task<()>>,
    pub(super) has_reported_end: bool,
    settle_until: Instant,
    pub(super) rows: u32,
    pub(super) hdr: Hdr,
    is_frame_scheduled: bool,
    // Frames that another window was asked for don't count any more.
    frame_request: u64,
    shown: Option<Shown>,
    pub(super) load: Option<Task<()>>,
    pub(super) audio_load: Option<Task<()>>,
    ticker: Option<Task<()>>,
    activation: Option<Subscription>,
    visibility: Option<Subscription>,
    pub(super) is_window_visible: bool,
    _settings: Subscription,
    _extensions: Subscription,
    _user_extensions: [Subscription; 2],
    _brandings: Subscription,
    _release: Subscription,
}

impl EventEmitter<PlayerEvent> for PlayerView {}

// Whether music starts at the beginning while other videos go on where they were left.
pub(super) fn restarts_music(cx: &App) -> bool {
    let settings = cx.global::<Settings>();
    settings.resumes && !settings.playback.continues_music
}

impl PlayerView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // Closing the window releases it, before the app quits.
        let release = cx.on_release(|this, _| this.close());
        let now = Instant::now();
        let extensions = UserExtensions::of(cx);
        let user_extensions = [
            cx.observe(&extensions, |_, _, cx| cx.notify()),
            cx.subscribe(&extensions, |this, _, event, cx| match event {
                UserExtensionEvent::GoTo(time) => this.seek(*time, cx),
                UserExtensionEvent::Asked(ask) => this.carry_out(*ask, cx),
                UserExtensionEvent::Notice(_) => {}
            }),
        ];
        Self {
            backend: cx.global::<Backend>().clone(),
            focus: cx.focus_handle(),
            stage: Stage::Idle,
            content: None,
            ads: AdBreak::default(),
            ad_reasons: AdReasons::default(),
            video_id: None,
            start: 0.0,
            wishes: Wishes::default(),
            prepared: None,
            left_off: left_off(cx),
            keeps_place: false,
            place_owner: Arc::default(),
            kept_at: now,
            speed: 1.0,
            usual_speed: UsualSpeed::default(),
            is_speed_dragged: false,
            menu: None,
            menu_scroll: ScrollHandle::new(),
            context_menu: None,
            context_time: None,
            context_choice: None,
            menu_closed_at: None,
            are_stats_open: false,
            shows_time_left: false,
            is_looping: false,
            chapter_loop: None,
            section: SectionLoop::default(),
            boost: 100,
            picture: PictureLook::default(),
            sleep: SleepTimer::default(),
            notes: Notes::default(),
            watermark: None,
            hides_graph: hides(Part::ReplayGraph, cx),
            promotion: None,
            cards: CardsButton::default(),
            on_video: OnVideo::default(),
            shown_on: ShownOn::default(),
            shots: Shots::new(cx),
            is_held_back: false,
            shape: Shape::Page,
            pip: PipState::new(1.0),
            has_previous: false,
            facts: Facts::default(),
            breaks: Breaks::default(),
            coming: Coming::default(),
            asked: Asked::default(),
            hush: Hush::default(),
            preview: Preview::default(),
            end_screen: EndScreen::default(),
            dark: Theme::new(WindowAppearance::Dark, cx),
            volume_panel: VolumePanel::default(),
            progress: Progress::default(),
            feedback: Feedback::default(),
            hold: None,
            around: LookAround::default(),
            segments: SegmentMarks::default(),
            captions: CaptionState::new(cx.global::<Settings>().captions.look.clone()),
            picked_audio: None,
            offline: None,
            waits_since: None,
            glow: GlowState::default(),
            controls: Transition::at(0.0),
            cover: Cover::default(),
            extras: Transition::at(0.0),
            visible_until: now,
            area: Size::default(),
            is_hovered: false,
            mouse: Point::default(),
            is_click_used: false,
            click: None,
            has_reported_end: false,
            settle_until: now,
            rows: 720,
            hdr: Hdr::default(),
            countdown: Countdown::default(),
            is_frame_scheduled: false,
            frame_request: 0,
            shown: None,
            load: None,
            audio_load: None,
            ticker: None,
            activation: None,
            visibility: None,
            is_window_visible: true,
            _settings: cx.observe_global::<Settings>(|this, cx| {
                this.follow_picture(cx);
                this.follow_channel_speed(cx);
            }),
            _extensions: cx.observe_global::<Extensions>(|this, cx| {
                this.hides_graph = hides(Part::ReplayGraph, cx);
                this.load_segments_unless_live(cx);
                this.follow_channel_speed(cx);
                this.follow_picture(cx);
                this.let_go_of_hidden(cx);
            }),
            _user_extensions: user_extensions,
            _brandings: Extensions::redraw_with_brandings(cx),
            _release: release,
        }
    }

    pub fn open(&mut self, video_id: String, start: f64, cx: &mut Context<Self>) {
        self.close();
        self.prepare(video_id.clone(), start, cx);
        let is_expected = self.coming.take_expected(&video_id);
        let prepared = self.prepared.take().filter(|(id, _)| *id == video_id).map(|(_, prepared)| prepared);
        let youtube = self.backend.youtube.clone();
        let rows = cx.global::<Settings>().playback.quality.map_or(Rows::Shown(self.rows), Rows::Chosen);
        let hdr = self.hdr;
        let audio = self.audio_wish(cx);
        let av1 = cx.global::<Settings>().playback.av1;
        let left_off = (start <= 0.0 && restarts_music(cx)).then(|| self.left_off.clone());
        let load = self.backend.run(async move {
            match prepared {
                Some(prepared) => Ok(prepared),
                None => {
                    let loaded = Loaded::load(&youtube, &video_id, rows, hdr, av1, &audio).await?;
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
                let followed = loaded.and_then(|loaded| this.follow(loaded, start, is_expected, cx));
                this.on_followed(followed, start, cx);
            });
        }));
        self.wake(cx);
    }

    pub(super) fn on_followed(&mut self, followed: Result<()>, start: f64, cx: &mut Context<Self>) {
        if let Err(error) = followed {
            if self.open_saved_instead(&error, start, cx) {
                return;
            }
            if self.warn(&error) {
                self.wake(cx);
                return;
            }
            self.fail(&error);
            if error.downcast_ref::<Refused>().is_some_and(|refused| !refused.needs_sign_in()) {
                cx.emit(PlayerEvent::Refused);
            }
            self.await_start(&error, cx);
        }
        self.wake(cx);
    }

    pub(super) fn prepare(&mut self, video_id: String, start: f64, cx: &mut Context<Self>) {
        if self.video_id.as_ref() != Some(&video_id) {
            self.picked_audio = None;
            // The page only tells them once.
            self.facts = Facts::default();
            self.cards = CardsButton::default();
            self.forget_picked_speed();
        }
        self.video_id = Some(video_id);
        self.stage = Stage::Loading;
        self.start = start;
        self.visible_until = Instant::now() + CONTROLS_TIMEOUT;
        self.boost = 100;
        self.section = SectionLoop::default();
        self.reset_picture(cx);
        self.start_speed(cx);
    }

    // What is hidden can't be switched off any more, so it stops.
    fn let_go_of_hidden(&mut self, cx: &mut Context<Self>) {
        if hides(Part::VolumeBoost, cx) {
            self.stop_boost(cx);
        }
        if hides(Part::SectionLoop, cx) {
            self.section = SectionLoop::default();
        }
        cx.notify();
    }

    pub fn close(&mut self) {
        self.countdown = Countdown::default();
        self.keep_place();
        if let Some(mut content) = self.content.take() {
            // The window's last picture can keep the playback alive.
            content.screen.playback.stop();
            if let Some(url) = content.reports.finish() {
                let youtube = self.backend.youtube.clone();
                self.backend.finish(async move { youtube.report(url).await });
            }
        }
        self.ads.stop();
        self.ads = AdBreak::default();
        self.ad_reasons = AdReasons::default();
        self.load = None;
        self.audio_load = None;
        self.menu = None;
        self.context_menu = None;
        self.context_choice = None;
        self.hold = None;
        self.let_go_of_view();
        self.click = None;
        self.progress = Progress::default();
        self.breaks = Breaks::default();
        self.coming.forget_video();
        self.asked.forget_video();
        self.hush = Hush::default();
        self.end_screen = EndScreen::default();
        self.segments = SegmentMarks::default();
        self.captions.clear();
        self.is_looping = false;
        self.chapter_loop = None;
        self.context_time = None;
        self.section = SectionLoop::default();
        self.boost = 100;
        self.watermark = None;
        self.promotion = None;
        self.on_video = OnVideo::default();
        self.is_held_back = false;
        self.has_reported_end = false;
        self.offline = None;
        self.waits_since = None;
        self.wishes = Wishes::default();
        self.stage = Stage::Idle;
    }

    fn fail(&mut self, error: &anyhow::Error) {
        let (message, needs_sign_in) = explain(error, self.backend.youtube.account().is_signed_in());
        self.stage = Stage::Failed { message, needs_sign_in };
    }

    pub fn retry(&mut self, cx: &mut Context<Self>) {
        let position = self.place_to_reload().unwrap_or(self.start);
        let Some(video_id) = self.video_id.clone() else { return };
        // Opening forgets them, and nobody asks for them a second time.
        let (section, wishes) = (self.section.take_range(), take(&mut self.wishes));
        if self.offline().is_some_and(|offline| !offline.is_instead) {
            self.open_saved(video_id, position, cx);
        } else {
            self.open(video_id, position, cx);
        }
        self.wishes = wishes;
        if let Some(section) = section {
            self.repeat_later(section, cx);
        }
    }

    // A link with a time, or a card that played, knows better.
    pub(super) fn place_to_start(&mut self, player: &Player, start: f64, cx: &App) -> f64 {
        self.keeps_place = cx.global::<Settings>().resumes;
        self.place_owner = self.left_off.owner();
        if !self.keeps_place {
            self.left_off.clear(&self.backend);
        }
        let starts_over = restarts_music(cx) && self.left_off.is_music(&player.video_id) == Some(true);
        if start <= 0.0 && self.keeps_place && player.live.is_none() && !starts_over {
            self.start = self.left_off.start(&player.video_id, player.duration, player.left_at);
        }
        self.start
    }

    fn keep_place(&mut self) {
        self.kept_at = Instant::now();
        let Some(content) = self.content.as_ref().filter(|content| self.keeps_place && content.live.is_none()) else {
            return;
        };
        let player = &content.player;
        let position = content.screen.playback.position();
        self.left_off.keep(&self.place_owner, &player.video_id, position, player.duration, &self.backend);
    }

    pub(super) fn start(
        &mut self,
        prepared: Prepared,
        decision: &Decision,
        start: f64,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let Prepared { loaded, screen } = prepared;
        // Whoever opened it at a certain time wants it there.
        let wished = decision.start.filter(|_| start <= 0.0 && loaded.player.live.is_none());
        let start = self.place_to_start(&loaded.player, start, cx);
        let start = wished.unwrap_or(start);
        self.start = start;
        self.hush.video = decision.is_muted;
        if loaded.player.is_live() && self.speed != 1.0 {
            self.play_at(1.0, cx);
        }
        let options = Options {
            start,
            playing: loaded.player.ads.is_empty() && !self.is_held_back,
            gain: self.loudness(self.hush.video, cx) * normalization(loaded.audio.loudness_db),
            speed: self.speed,
        };
        let screen = match screen {
            Some(screen) => {
                // It has loaded as it was elsewhere, and may be told something else meanwhile.
                screen.playback.set_gain(options.gain);
                screen.playback.set_speed(options.speed);
                screen
            }
            None => loaded.open(&self.backend, &options, None)?,
        };
        self.ads = AdBreak::new(loaded.player.ads.clone());
        self.breaks = Breaks::new(&loaded.player, start);
        self.end_screen = EndScreen::new(&loaded.player);
        self.watermark = loaded.player.watermark.clone().map(Mark::from);
        self.promotion = loaded.player.paid_promotion.as_ref().map(|promotion| Promotion::new(promotion, start));
        let mut qualities = Qualities::new(loaded.video, self.hdr.offered(&loaded.player));
        if cx.global::<Settings>().playback.quality.is_some() {
            // Auto would change it again.
            qualities.shown.choice = Some(qualities.shown.format.label.clone());
        }
        self.content = Some(Content {
            reports: Reports::new(&loaded.player),
            player: Arc::new(loaded.player),
            screen,
            qualities,
            audio: loaded.audio,
            live: loaded.live,
        });
        self.coming.on_start();
        self.consult_about_breaks(cx);
        self.load_segments_unless_live(cx);
        self.grant_quality(cx);
        self.next_ad(cx);
        Ok(())
    }

    pub(super) fn next_ad(&mut self, cx: &mut Context<Self>) {
        self.ad_reasons = AdReasons::default();
        let Some(ad) = self.ads.start_next() else {
            self.stage = Stage::Video;
            let place = self.breaks.running.take();
            let goes_on = !self.is_held_back && place != Some(BreakPlace::AfterVideo);
            if let Some(content) = self.content.as_ref().filter(|_| goes_on) {
                content.screen.playback.play();
            }
            if place.is_none() {
                self.start_captions(cx);
                self.grant_captions(cx);
            }
            self.wake(cx);
            return;
        };
        self.stage = Stage::Ad;
        self.hush.ad = self.coming.is_quiet(&ad);
        let (youtube, rows) = (self.backend.youtube.clone(), self.rows);
        let load = self.backend.run(async move {
            let video_id = ad.video_id.ok_or_else(|| anyhow::anyhow!("the ad has no video"))?;
            Loaded::load_ad(&youtube, &video_id, rows).await
        });
        self.load = Some(cx.spawn(async move |this, cx| {
            let loaded = load.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = loaded.and_then(|loaded| this.start_ad(&loaded, cx)) {
                    log::log!(unless_offline(&error, Level::Warn), "an ad didn't load: {error:#}");
                    this.report_ad(AdEvent::Error);
                    // It would refuse the next one as well.
                    if error.downcast_ref::<Refused>().is_some_and(Refused::needs_sign_in) {
                        this.ads.skip_rest();
                    }
                    this.next_ad(cx);
                }
                this.wake(cx);
            });
        }));
        self.wake(cx);
    }

    fn start_ad(&mut self, loaded: &Loaded, cx: &mut Context<Self>) -> Result<()> {
        let normalization = normalization(loaded.audio.loudness_db);
        let next = self.content.as_ref().map(|content| content.screen.clone());
        let playing = !self.is_held_back;
        let options =
            Options { start: 0.0, playing, gain: self.loudness(self.hush.ad, cx) * normalization, speed: 1.0 };
        let screen = loaded.open(&self.backend, &options, next)?;
        if let Some(ad) = &mut self.ads.current {
            ad.screen = Some(screen);
            ad.normalization = normalization;
        }
        Ok(())
    }

    pub(super) fn report_ad(&self, event: AdEvent) {
        if let Some(running) = &self.ads.current {
            let (youtube, ad) = (self.backend.youtube.clone(), running.ad.clone());
            self.backend.forget(async move {
                youtube.report_ad(&ad, event).await;
                Ok(())
            });
        }
    }

    pub(super) fn skip_ad(&mut self, cx: &mut Context<Self>) {
        let Some(ad) = &self.ads.current else { return };
        let position = ad.screen.as_ref().map_or(0.0, |screen| screen.playback.position());
        if ad.seconds_until_skip(position).is_some_and(|left| left <= 0.0) {
            if ad.has_started {
                self.report_ad(AdEvent::Skip);
            }
            self.next_ad(cx);
        }
    }

    pub(super) fn visit_advertiser(&mut self, cx: &mut Context<Self>) {
        let url = self.ads.current.as_ref().and_then(|running| running.ad.click_url.clone());
        if let Some(url) = url.filter(|url| url.starts_with("https://") || url.starts_with("http://")) {
            self.report_ad(AdEvent::Click);
            open_in_browser(&url, cx);
            self.set_playing(false, cx);
        }
    }

    pub(super) fn screen(&self) -> Option<&Arc<Screen>> {
        match self.stage {
            Stage::Ad => self.ads.current.as_ref()?.screen.as_ref(),
            Stage::Video => self.content.as_ref().map(|content| &content.screen),
            _ => None,
        }
    }

    pub(super) fn status(&self) -> Option<Status> {
        self.screen().map(|screen| screen.playback.status())
    }

    // Playing, and not stuck on a stream that broke.
    pub fn is_running(&self) -> bool {
        self.is_playing() && self.status().is_none_or(|status| status.error.is_none())
    }

    // When YouTube answered for the video that plays from there.
    pub fn answered_at(&self) -> Option<Instant> {
        let content = self.content.as_ref().filter(|_| matches!(self.stage, Stage::Video))?;
        let playback = &content.screen.playback;
        let plays = playback.status().phase == Phase::Playing && playback.stats().shown > 0;
        content.player.answered_at.filter(|_| plays)
    }

    // Where the video is, for as long as it plays.
    pub fn moment(&self, video_id: &str) -> Option<Moment> {
        if self.is_ad() || self.video_id.as_deref() != Some(video_id) || !self.is_playing() {
            return None;
        }
        if self.is_live() {
            return self.live_moment();
        }
        let duration = self.content.as_ref()?.player.duration;
        Some(Moment { position: self.status()?.position, speed: self.rate(), duration })
    }

    // The same, and whether it's paused.
    pub fn moment_or_pause(&self, video_id: &str) -> Option<(Moment, bool)> {
        if let Some(moment) = self.moment(video_id) {
            // It still counts as playing for a moment after the last picture.
            let is_over = moment.duration > 0.0 && moment.position >= moment.duration && !self.is_looping;
            return (!is_over).then_some((moment, false));
        }
        let is_here = matches!(self.stage, Stage::Video) && self.video_id.as_deref() == Some(video_id);
        if !is_here || self.is_playing() || self.has_ended() {
            return None;
        }
        let moment = if self.is_live() {
            self.live_moment()?
        } else {
            let duration = self.content.as_ref()?.player.duration;
            Moment { position: self.status()?.position, speed: self.rate(), duration }
        };
        Some((moment, true))
    }

    pub(super) fn is_ad(&self) -> bool {
        matches!(self.stage, Stage::Ad)
    }

    pub(super) fn has_ad_started(&self) -> bool {
        self.is_ad() && self.ads.current.as_ref().is_some_and(|ad| ad.has_started)
    }

    fn has_quality_opened(&self) -> bool {
        self.content.as_ref().is_some_and(|content| content.qualities.opened.is_some())
    }

    // Keeps the picture and the controls up to date until nothing changes any more.
    pub(super) fn wake(&mut self, cx: &mut Context<Self>) {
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

    fn is_idle(&self, cx: &App) -> bool {
        if Instant::now() <= self.settle_until
            || self.has_quality_opened()
            || (!self.is_small() && self.glow.is_fading(cx))
        {
            return false;
        }
        match (self.screen(), self.status()) {
            (Some(screen), Some(status)) => {
                let is_loading = status.error.is_none() && screen.playback.is_picture_pending();
                matches!(status.phase, Phase::Paused | Phase::Ended) && !is_loading
            }
            // An ad that doesn't load has to be given up on.
            _ => !self.is_ad(),
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let status = self.status();
        if self.is_ad() {
            self.tick_ad(status.as_ref(), cx);
        } else if let Some(status) = &status {
            self.tick_video(status, cx);
        }
        self.scrub(cx);
        self.note_stall(status.as_ref());
        let is_counted = self.countdown.follow(self.start_of_wait(status.as_ref()));
        let shown = Shown {
            phase: status.as_ref().map(|status| status.phase),
            position: status.as_ref().map_or(0, |status| (status.position * 4.0) as i64),
            has_error: status.is_some_and(|status| status.error.is_some()),
            are_controls_visible: self.are_controls_visible(),
            prompt: self.prompt(),
            end_cards: self.due_end_cards(cx),
            has_reported_end: self.has_reported_end,
            live: self.live_look(),
            is_watermark_due: self.is_watermark_due(cx),
            is_promotion_due: self.is_promotion_due(),
            teaser: self.due_teaser(cx),
        };
        let is_changed = self.shown.as_ref().is_none_or(|last| {
            let is_position_visible = shown.are_controls_visible
                || self.shape == Shape::Mini
                || self.is_ad()
                || (self.are_stats_open && !self.is_small());
            last.phase != shown.phase
                || last.has_error != shown.has_error
                || last.prompt != shown.prompt
                || last.end_cards != shown.end_cards
                || last.live != shown.live
                || last.is_watermark_due != shown.is_watermark_due
                || last.is_promotion_due != shown.is_promotion_due
                || last.teaser != shown.teaser
                || last.has_reported_end != shown.has_reported_end
                || last.are_controls_visible != shown.are_controls_visible
                || (is_position_visible && last.position != shown.position)
        });
        if is_changed || is_counted {
            self.shown = Some(shown);
            cx.notify();
        }
        let is_idle = self.is_idle(cx);
        if is_idle {
            self.ticker = None;
        }
        !is_idle
    }

    // When the video can start that the person is waiting for.
    fn start_of_wait(&self, status: Option<&Status>) -> Option<Instant> {
        let is_waiting = matches!(self.stage, Stage::Video)
            && status.is_some_and(|status| status.phase == Phase::Buffering && status.error.is_none());
        let content = self.content.as_ref().filter(|_| is_waiting)?;
        content.player.available_at.filter(|_| content.screen.playback.stats().shown == 0)
    }

    fn tick_ad(&mut self, status: Option<&Status>, cx: &mut Context<Self>) {
        let events = self.ads.current.as_mut().map(|ad| ad.events(status)).unwrap_or_default();
        for &event in &events {
            self.report_ad(event);
        }
        if matches!(events.last(), Some(AdEvent::Complete | AdEvent::Error)) {
            self.next_ad(cx);
        }
    }

    // Once by itself, if the stream never came and the request for it had something in it that isn't ours.
    fn retry_plainly(&self, cx: &mut Context<Self>) {
        let has_started = self.screen().is_none_or(|screen| screen.playback.stats().shown > 0);
        let video_id = self.video_id.as_ref().filter(|_| !has_started && self.offline().is_none());
        if video_id.is_some_and(|video_id| self.backend.youtube.leave_out_additions(video_id)) {
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, Self::retry);
            });
        }
    }

    fn tick_video(&mut self, status: &Status, cx: &mut Context<Self>) {
        if status.error.is_some() {
            self.retry_plainly(cx);
        }
        let state = match status.phase {
            Phase::Playing => PlayState::Playing,
            Phase::Ended => PlayState::Ended,
            Phase::Paused | Phase::Buffering => PlayState::Paused,
        };
        let rate = self.rate();
        let Some(content) = &mut self.content else { return };
        for url in content.reports.update(status.position, rate, state) {
            let youtube = self.backend.youtube.clone();
            self.backend.forget(async move { youtube.report(url).await });
        }
        if status.phase == Phase::Ended && !self.progress.is_dragged() && !self.repeats_section() {
            if !self.pass_last_break(status.position, cx) {
                self.on_end(cx);
            }
            if self.is_ad() {
                return;
            }
        }
        if status.phase == Phase::Playing && self.kept_at.elapsed() >= KEEP_PLACE_EVERY {
            self.keep_place();
        }
        self.pass_to_extensions(status.position, cx);
        // Nothing asks for frames while the window is minimized.
        self.pass_segments(cx);
        self.pass_breaks(cx);
        self.repeat_section(status.phase, status.position, cx);
        self.settle_quality(cx);
        if let Some(content) = &self.content
            && let Some(format) = content.qualities.upgrade(&content.player, self.hdr, self.rows)
        {
            self.load_video(Quality { format, choice: None }, cx);
        }
    }

    fn on_end(&mut self, cx: &mut Context<Self>) {
        if self.sleeps_at_end() {
            cx.notify();
        } else if self.is_looping && !self.is_or_was_live() {
            self.play_or_pause(true, cx);
        } else if !self.has_reported_end {
            self.has_reported_end = true;
            cx.emit(PlayerEvent::Ended);
        }
    }

    fn on_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_frame_scheduled = false;
        let Some(screen) = self.screen() else { return };
        let is_new_picture = screen.playback.poll();
        if is_new_picture {
            self.glow.on_picture();
            self.fit_pip(window);
            if self.moves_on_video(cx) {
                cx.notify();
            }
        }
        if is_new_picture || (!self.is_small() && self.glow.takes_step(cx)) {
            request_present(window);
        }
        if let Some(content) = &self.content {
            self.pass_captions(content.screen.playback.position(), cx);
        }
        self.pass_segments(cx);
        self.pass_breaks(cx);
        if self.preview.is_large && !self.wants_large_preview() {
            cx.notify();
        }
        self.schedule_frame(window, cx);
    }

    fn schedule_frame(&mut self, window: &Window, cx: &Context<Self>) {
        if self.is_frame_scheduled || self.screen().is_none() || self.is_idle(cx) {
            return;
        }
        self.is_frame_scheduled = true;
        let rest = self.screen().map_or(Duration::ZERO, |screen| screen.playback.rest());
        let (this, request) = (cx.weak_entity(), self.frame_request);
        window.on_refresh_after(rest, move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                if this.frame_request == request {
                    this.on_frame(window, cx);
                }
            });
        });
    }

    // A window that is hidden or minimized may never bring the frame it was asked for.
    pub(super) fn forget_frame(&mut self) {
        self.frame_request += 1;
        self.is_frame_scheduled = false;
    }

    pub(super) fn set_playing(&mut self, playing: bool, cx: &mut Context<Self>) {
        self.asked.on_press();
        self.play_or_pause(playing, cx);
    }

    // Without the person.
    pub(super) fn play_or_pause(&mut self, playing: bool, cx: &mut Context<Self>) {
        self.is_held_back = !playing && self.screen().is_none();
        let Some(status) = self.status() else { return };
        let Some(screen) = self.screen().cloned() else { return };
        // The next tick moves on from an ad that has ended.
        if self.is_ad() && status.phase == Phase::Ended {
            return;
        }
        match (playing, status.phase) {
            (true, Phase::Ended) => {
                self.leave_end(cx);
                screen.playback.seek(0.0);
                screen.playback.play();
            }
            (true, _) => screen.playback.play(),
            (false, _) => screen.playback.pause(),
        }
        if playing {
            self.progress.fine.is_open = false;
        }
        if self.has_ad_started() && playing == (status.phase == Phase::Paused) {
            self.report_ad(if playing { AdEvent::Resume } else { AdEvent::Pause });
        }
        self.wake(cx);
    }

    pub fn replay(&mut self, cx: &mut Context<Self>) {
        self.set_playing(true, cx);
    }

    fn leave_end(&mut self, cx: &mut Context<Self>) {
        if take(&mut self.has_reported_end) {
            cx.emit(PlayerEvent::Replayed);
        }
    }

    // Also while it's still loading, or waiting for a drag on the progress bar.
    pub fn has_failed(&self) -> bool {
        matches!(self.stage, Stage::Failed { .. })
    }

    pub fn is_playing(&self) -> bool {
        self.progress.resumes()
            || self.status().is_some_and(|status| match status.phase {
                Phase::Playing | Phase::Buffering => true,
                Phase::Ended => self.is_looping && !self.is_ad() && !self.is_or_was_live(),
                Phase::Paused => false,
            })
    }

    pub(super) fn toggle_playing(&mut self, cx: &mut Context<Self>) {
        self.set_playing(!self.is_playing(), cx);
    }

    pub(super) fn toggle_playing_with_icon(&mut self, cx: &mut Context<Self>) {
        self.show_playing_icon();
        self.toggle_playing(cx);
    }

    // The icon says what happens, not what the video is doing.
    fn show_playing_icon(&mut self) {
        if self.status().is_some() {
            self.feedback.show(if self.is_playing() { Icon::Pause } else { Icon::Play }, None);
        }
    }

    // Ads can't be seeked, like on the website.
    pub fn seek(&mut self, position: f64, cx: &mut Context<Self>) {
        self.asked.on_press();
        self.jump_to(position, cx);
    }

    // Without the person.
    pub(super) fn jump_to(&mut self, position: f64, cx: &mut Context<Self>) {
        let Some(position) = self.reachable(position) else { return };
        if let (Stage::Video, Some(content)) = (&self.stage, &self.content) {
            content.screen.playback.seek(position);
            self.on_jump(position, cx);
        }
    }

    pub(super) fn on_jump(&mut self, position: f64, cx: &mut Context<Self>) {
        self.leave_chapter(position);
        self.breaks.on_seek(position);
        if position < self.duration() {
            self.leave_end(cx);
        }
        self.wake(cx);
    }

    pub(super) fn duration(&self) -> f64 {
        let known = self.content.as_ref().map_or(0.0, |content| content.player.duration);
        self.status().map(|status| status.duration).filter(|&duration| duration > 0.0).unwrap_or(known)
    }

    pub(super) fn save_settings(&self, cx: &App) {
        cx.global::<Settings>().save(cx);
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    pub(super) fn play_at(&mut self, speed: f64, cx: &mut Context<Self>) {
        self.speed = speed;
        if let Some(content) = &self.content {
            content.screen.playback.set_speed(self.rate());
        }
        self.wake(cx);
    }

    pub(super) fn set_quality(&mut self, choice: Option<String>, cx: &mut Context<Self>) {
        self.settle_quality(cx);
        let Some(content) = &mut self.content else { return };
        let format = content.qualities.format_of(choice.as_deref(), &content.player, self.hdr, self.rows);
        let Some(format) = format else { return };
        if let Some(quality) = content.qualities.choose(format, choice) {
            self.load_video(quality, cx);
        }
        cx.notify();
    }

    fn load_video(&mut self, quality: Quality, cx: &mut Context<Self>) {
        let Some(content) = &mut self.content else { return };
        let (youtube, player, format) = (self.backend.youtube.clone(), content.player.clone(), quality.format.clone());
        let live = content.live.clone();
        let load = self.backend.run(async move { video_track(&youtube, live.as_ref(), &player, &format).await });
        let task = cx.spawn(async move |this, cx| {
            let track = load.await;
            let _ = this.update(cx, |this, cx| {
                this.settle_quality(cx);
                let Some(content) = &mut this.content else { return };
                let Some((quality, _)) = content.qualities.requested.take() else { return };
                match track.and_then(|track| content.screen.set_video(track)) {
                    Ok(()) => content.qualities.opened = Some(quality),
                    Err(error) => {
                        log::warn!("the quality didn't change: {error:#}");
                        this.on_failed_quality(quality, cx);
                    }
                }
                this.wake(cx);
            });
        });
        content.qualities.requested = Some((quality, task));
    }

    fn settle_quality(&mut self, cx: &mut Context<Self>) {
        let Some(content) = &mut self.content else { return };
        match content.qualities.settle(&content.screen.playback) {
            Settled::No { has_new_picture: false } => {}
            Settled::No { has_new_picture: true } | Settled::Yes => cx.notify(),
            Settled::Failed(quality) => {
                self.on_failed_quality(quality, cx);
                cx.notify();
            }
        }
    }

    fn on_failed_quality(&mut self, quality: Quality, cx: &mut Context<Self>) {
        let Some(content) = &mut self.content else { return };
        let failed = quality.format.label;
        if quality.choice.is_some() && content.qualities.requested.is_none() {
            let kept = &content.qualities.wanted().format.label;
            cx.emit(PlayerEvent::Notice(format!("{failed} didn't load, so the video stays at {kept}.").into()));
        }
        content.qualities.failed.push(failed);
    }

    pub(super) fn are_controls_visible(&self) -> bool {
        if self.is_small() {
            return self.are_mini_controls_visible();
        }
        let is_busy = self.menu.is_some()
            || self.context_menu.is_some()
            || self.progress.is_dragged()
            || self.section.is_dragged()
            // The card stands on the controls, and mustn't sink away from the pointer.
            || self.shots.is_pointed_at()
            || self.volume_panel.is_dragged()
            || self.around.is_dragged()
            || self.on_video.is_dragging();
        !self.is_fast() && (!self.is_playing() || is_busy || Instant::now() < self.visible_until)
    }

    pub(super) fn touch(&mut self, cx: &mut Context<Self>) {
        let were_visible = self.are_controls_visible();
        self.visible_until = Instant::now() + CONTROLS_TIMEOUT;
        if !were_visible {
            cx.notify();
        }
    }

    pub(super) fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Windows also reports a mouse that lies still.
        if event.position == self.mouse {
            return;
        }
        self.mouse = event.position;
        if self.is_pip() {
            self.show_pip_controls(cx);
            return;
        }
        self.is_hovered = true;
        if self.drag_panel(event.position, event.pressed_button == Some(MouseButton::Left), cx) {
            return;
        }
        self.cancel_hold_after(event.position);
        self.touch(cx);
    }

    fn on_hover(&mut self, is_hovered: &bool, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_pip() {
            return;
        }
        self.is_hovered = *is_hovered;
        if !is_hovered {
            self.visible_until = Instant::now();
        }
        cx.notify();
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.is_click_used = self.menu_closed_at.take() == Some(event.position);
        if !self.is_click_used && self.menu.is_none() && !self.is_small() {
            self.start_hold(Trigger::Mouse(event.position), cx);
        }
        if !self.is_click_used && self.menu.is_none() {
            self.grab_view(event.position);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_panel(cx);
        self.is_click_used |= self.end_hold(cx);
        self.is_click_used |= self.release_view(window, cx);
    }

    fn on_click(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        // GPUI also clicks a focused element with the space bar and Enter, which have their own meaning here.
        if matches!(event, ClickEvent::Keyboard(_)) {
            return;
        }
        window.focus(&self.focus, cx);
        self.on_video.unpin();
        // The click can come before the button is known to be up.
        if self.end_hold(cx) || self.release_view(window, cx) || self.is_click_used {
            return;
        }
        if self.menu.take().is_some() {
            cx.notify();
            return;
        }
        match self.shape {
            Shape::Page => {}
            Shape::Mini => {
                self.toggle_playing(cx);
                return;
            }
            // A press moves the window.
            Shape::Pip(_) => return,
        }
        self.touch(cx);
        if self.click.take().is_some() {
            self.feedback.hide_bezel();
        } else {
            self.show_playing_icon();
            self.click = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(CLICK_TIME).await;
                let _ = this.update(cx, |this, cx| {
                    this.click = None;
                    this.toggle_playing(cx);
                });
            }));
        }
        if event.click_count() == 2 {
            self.toggle_full_screen(window, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_full_screen(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let is_mini = self.is_small();
        let expand = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |_, cx| cx.emit(PlayerEvent::Expand));
        };
        // Without a video on this page, there's nothing that could grow or shrink.
        if self.is_open() && !(is_mini && window.is_fullscreen()) {
            Zoom::toggle_with(window, cx, is_mini.then(|| Box::new(expand) as _));
        } else {
            if is_mini {
                window.defer(cx, expand);
            }
            window.toggle_fullscreen();
        }
    }

    pub(super) fn is_small(&self) -> bool {
        self.shape != Shape::Page
    }

    pub(super) fn is_pip(&self) -> bool {
        matches!(self.shape, Shape::Pip(_))
    }

    // Windows rounds the corners of the window that picture-in-picture has.
    fn radius(&self, window: &Window, cx: &App) -> Pixels {
        match self.shape {
            Shape::Page => Self::page_radius(window, cx),
            Shape::Mini => px(CORNER_RADIUS),
            Shape::Pip(_) => px(0.0),
        }
    }

    pub(super) fn page_radius(window: &Window, cx: &App) -> Pixels {
        let is_filling = window.is_fullscreen() || is_theater(cx);
        px(if is_filling { 0.0 } else { CORNER_RADIUS })
    }

    // Moves what glides or fades, and asks for frames only until it has arrived.
    fn animate(&mut self, window: &Window, cx: &App) {
        let is_visible = self.are_controls_visible();
        let (time, curve) = if is_visible { (SHOW_TIME, APPEAR) } else { (HIDE_TIME, VANISH) };
        self.controls.go(if is_visible { 1.0 } else { 0.0 }, time, curve);
        self.animate_extras(is_visible);
        self.note_shot_focus(window, cx);
        // It isn't told that the pointer has left once it's gone.
        self.progress.is_at_peak &= is_visible && self.menu.is_none() && self.context_menu.is_none();
        let is_raised = is_visible && !self.is_pip() && self.previewed_time().is_some();
        self.progress.animate(is_raised, cx.reduce_motion());
        let is_fading = self.animate_end_screen(cx) | self.animate_teaser(cx);
        self.animate_watermark(cx);
        self.animate_promotion();
        let transitions = [&self.controls, &self.extras, &self.volume_panel.width, &self.captions.line];
        let is_moving = is_fading || self.feedback.is_running() || self.progress.is_moving();
        if is_moving || transitions.into_iter().any(Transition::is_running) {
            window.request_animation_frame();
        }
    }

    fn render_message(
        &self,
        message: SharedString,
        needs_sign_in: bool,
        radius: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let is_tiny = self.is_small() && self.area.width < px(TINY);
        let button = |id, label: SharedString| {
            div()
                .id(id)
                .px_4()
                .h(px(if is_tiny { 32.0 } else { 36.0 }))
                .flex()
                .items_center()
                .rounded_full()
                .bg(white(0.1))
                .hover(|style| style.bg(white(0.2)))
                .cursor_pointer()
                .text_size(px(14.0))
                .when(self.is_pip(), InteractiveElement::occlude)
                .child(label)
        };
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .px_8()
            .rounded(radius)
            .bg(black(0.8))
            .text_size(px(if self.is_small() { 14.0 } else { 18.0 }))
            .text_center()
            .selectable(true)
            // The buttons in its corners take the height that the message leaves.
            .when(is_tiny, |player| player.pt(px(32.0)).px_4().gap_2().text_size(px(12.0)).line_height(px(16.0)))
            .child(message)
            .child(if needs_sign_in {
                button("sign-in", word(Word::SignIn, cx)).on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PlayerEvent::SignIn);
                }))
            } else {
                button("try-again", "Try again".into()).on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.retry(cx);
                }))
            })
            .into_any_element()
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.menu == Some(Menu::Devices) {
            window.use_keyed_state("tv-search", cx, |_, cx| TvSearch::new(cx));
        }
        if self.is_elsewhere(window) {
            return self.render_elsewhere(window, cx).into_any_element();
        }
        self.follow_display(window, cx);
        self.schedule_frame(window, cx);
        self.leave_pip_controls(window, cx);
        self.animate(window, cx);
        self.activation.get_or_insert_with(|| {
            // The key can be released in another window.
            cx.observe_window_activation(window, |this, _, cx| {
                this.end_hold(cx);
                this.let_go_of_view();
            })
        });
        self.visibility.get_or_insert_with(|| {
            cx.observe_window_visibility(window, |this, visibility, _, cx| {
                this.is_window_visible = visibility.is_visible();
                if this.is_window_visible {
                    this.run_clock(cx);
                }
                // Extensions don't look at a video that nobody can see.
                cx.notify();
            })
        });
        let (is_small, is_pip) = (self.is_small(), self.is_pip());
        let is_sphere = self.is_sphere();
        let layout = Layout { backdrop: self.backdrop(BACKDROP), ..Layout::new(self.area, is_small) };
        self.load_previews(&layout, window, cx);
        self.preview.is_large = self.wants_large_preview();
        let status = self.status();
        let radius = self.radius(window, cx);
        if self.is_hovered && !self.are_controls_visible() {
            cx.hide_cursor_until_mouse_moves();
        }

        // The video's own picture stays until the first ad of a break has one.
        let paused = self.content.as_ref().filter(|_| self.breaks.running.is_some()).map(|content| &content.screen);
        let screen = self.screen().or(paused).cloned();
        let has_glow = self.ambient(window, cx).is_some();
        let glows_here = self.ambient_here(window, cx).is_some();
        let is_black = !glows_here || window.is_fullscreen() || is_light(cx);
        let has_screen = self.screen().is_some();
        let can_glow = cx.global::<Extensions>().ambient().is_some();
        let is_copying = !is_pip && Zoom::is_copying(cx);
        let filter = self.filter();
        let shown_on = self.shown_on.clone();
        let place = self.glow.place.clone();
        let measured = screen.clone();
        let zoom = Zoom::look(cx).filter(|_| !is_pip);
        let spot = (!is_pip).then(|| Zoom::spot(cx));
        let video = screen.filter(|_| !is_copying).map(|screen| {
            let video = Arc::new(Watched { screen, shown_on });
            move |window: &mut Window, spot: Spot| {
                paint_filtered_video(window, spot.picture, Corners::all(spot.picture_radius), filter, video);
            }
        });
        let is_above_page = zoom.is_some_and(Look::is_above_page);
        let (video, video_above) = if is_above_page { (None, video) } else { (video, None) };
        let this = cx.weak_entity();
        let picture = canvas(
            move |bounds, window, _| {
                let stats = measured.map(|screen| screen.playback.stats());
                let area = stats.as_ref().map_or(bounds, |stats| picture_in(bounds, stats));
                let has_video = has_screen && stats.is_some_and(|stats| stats.width > 0);
                place.set(Some(Place { player: bounds, picture: area }));
                let glow = if glows_here { 1.0 } else { 0.0 };
                let mut live = Spot::new(bounds, area, radius, window);
                (live.glow, live.is_black, live.can_glow, live.has_video) = (glow, is_black, can_glow, has_video);
                if let Some(spot) = &spot {
                    spot.set(Some(live));
                }
                live
            },
            move |bounds, live, window, cx| {
                let rows = (f32::from(bounds.size.height) * window.scale_factor()).round() as u32;
                let has_changed = this.update(cx, |this, _| {
                    this.rows = rows;
                    replace(&mut this.area, bounds.size) != bounds.size
                });
                if matches!(has_changed, Ok(true)) {
                    let this = this.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = this.update(cx, |_, cx| cx.notify());
                    });
                }
                match (video, zoom) {
                    (Some(video), Some(zoom)) => zoom.paint(live, window, video),
                    (Some(video), None) => video(window, live),
                    (None, _) => {}
                }
            },
        )
        .absolute()
        .inset_0();

        let error = match (&self.stage, &status) {
            (Stage::Failed { message, needs_sign_in }, _) => Some((message.clone(), *needs_sign_in)),
            (Stage::Video, Some(status)) if status.error.is_some() => Some((self.broken_message(), false)),
            _ => None,
        };
        let is_waiting = matches!(self.stage, Stage::Loading)
            || (self.is_ad() && status.is_none())
            || self.breaks.is_holding_end()
            || status.as_ref().is_some_and(|status| status.phase == Phase::Buffering);
        let has_mini_controls = is_small && self.controls.value() > 0.0;
        let uncovered = self.uncovered();
        let over_video = (uncovered > 0.0).then(|| {
            let captions = self.render_captions(&layout, cx).filter(|_| error.is_none());
            let on_video = self.render_on_video(captions.map(IntoElement::into_any_element), &layout, cx);
            div()
                .absolute()
                .inset_0()
                .opacity(uncovered)
                .children(self.render_end_cards(radius, window, cx))
                .children(self.render_promotion(&layout, window, cx))
                .children(self.render_watermark(&layout, window, cx))
                .children(on_video)
        });

        div()
            .id("player")
            .direction(Direction::LeftToRight)
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(radius)
            .when(!has_glow, |player| player.bg(rgb(0x000000)))
            .text_color(rgb(0xffffff))
            .when(is_pip, |player| player.moves_window().child(Self::watch_pip_mouse(cx)))
            // The page around the player has the same focus, but doesn't hear about released keys.
            .track_focus(&self.focus)
            .on_key_up(cx.listener(Self::on_key_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            // Keys don't move the mouse away.
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(Self::on_hover))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_click(cx.listener(Self::on_click))
            .on_scroll(cx.listener(Self::on_wheel))
            .when_some(self.view_cursor(), Styled::cursor)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.menu.take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.context_choice = None;
                    this.context_time = None;
                    this.context_menu = (this.content.is_some() && !this.is_small()).then_some(event.position);
                    cx.notify();
                }),
            )
            .when_some(zoom, |player, zoom| player.opacity(zoom.player_opacity()))
            .when(is_copying, |player| player.opacity(0.0))
            .child(picture)
            .when(is_sphere, |player| player.child(Self::watch_view_drag(cx)))
            .children(zoom.filter(|_| is_above_page).map(|zoom| zoom.paint_above_page(video_above, cx)))
            .children(self.render_cover())
            .children(self.render_slate(&layout, radius, cx))
            .children(self.render_warning(radius, cx))
            .children(self.render_large_preview(radius))
            .children(over_video)
            .children(self.render_end_grid(&layout, radius, cx))
            .when(is_waiting && error.is_none() && !(has_mini_controls && status.is_some()), |player| {
                player.child(Self::render_spinner()).children(self.render_countdown())
            })
            .when(self.are_stats_open && !is_small, |player| player.children(self.render_stats(window, cx)))
            .when_some(error.clone(), |player, (message, needs_sign_in)| {
                player.child(self.render_message(message, needs_sign_in, radius, cx))
            })
            .when(is_small, |player| {
                player.child(self.render_mini(status.as_ref().filter(|_| error.is_none()), &layout, window, cx))
            })
            .child(self.feedback.view(&layout, !has_mini_controls))
            .when(self.is_fast(), |player| player.child(Self::render_hold()))
            .when(self.is_stalled() && error.is_none(), |player| player.child(self.render_stall()))
            .when(self.is_ad(), |player| player.children(self.render_ad(&layout, cx)))
            .when(error.is_none() && self.menu.is_none() && self.previewed_time().is_none(), |player| {
                player.children(
                    self.render_prompt(&layout, cx).filter(|_| uncovered > 0.0).map(|it| it.opacity(uncovered)),
                )
            })
            .when_some(status.filter(|_| error.is_none() && !is_small), |player, status| {
                player.children(self.render_controls(&status, &layout, window, cx))
            })
            .children(self.render_view_pad(window, cx).filter(|_| error.is_none()))
            .children(self.render_cards_button(&layout, window, cx).filter(|_| error.is_none()))
            .children(self.render_note(&layout, window, cx))
            .children(self.render_shot(&layout, window, cx))
            .children(self.render_ad_reasons(&layout, cx))
            .children(self.render_menu(&layout, window, cx))
            .children(self.render_context_menu(cx))
            .when(matches!(self.stage, Stage::Loading) && !is_small, |player| {
                // The website shows an empty progress bar while it loads.
                player.child(div().absolute().bottom_0().left_0().w(px(0.0)).h(px(3.0)).bg(rgb(BRAND)))
            })
            .into_any_element()
    }
}

// Where the picture goes in the player. One that goes all around the person has no shape of its own.
pub fn picture_in(bounds: Bounds<Pixels>, stats: &Stats) -> Bounds<Pixels> {
    if stats.is_sphere { bounds } else { fit(bounds, stats.width, stats.height) }
}

pub(super) fn fit(bounds: Bounds<Pixels>, width: u32, height: u32) -> Bounds<Pixels> {
    if width == 0 || height == 0 {
        return bounds;
    }
    let scale = (f32::from(bounds.size.width) / width as f32).min(f32::from(bounds.size.height) / height as f32);
    let area = size(px(width as f32 * scale), px(height as f32 * scale));
    // Rounding leaves less than a pixel of black next to a video that already fits.
    if (bounds.size.width - area.width).abs() < px(1.0) && (bounds.size.height - area.height).abs() < px(1.0) {
        return bounds;
    }
    Bounds::centered_at(bounds.center(), area)
}
