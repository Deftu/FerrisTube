use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_backend::{Loaded, Screen, normalization};
use ferristube_gpui_sys::{paint_video, request_present};
use ferristube_player::{Options, Phase};
use gpui::prelude::*;
use gpui::{Context, Corners, Direction, Div, FontWeight, SharedString, Task, Window, canvas, div, fill, px};
use log::Level;

use super::CardHover;
use super::buttons::picture_button;
use super::rest::{Fault, is_refused_stream};
use crate::backend::{Backend, unless_offline};
use crate::cards::{RADIUS, progress_bar};
use crate::icons::Icon;
use crate::navigation::PageEvent;
use crate::player::{Overlay, PlayerView, captions_over, clock, picture_in};
use crate::settings::Settings;
use crate::theme::{black, white};

const WAIT: Duration = Duration::from_millis(500);
const ROWS: u32 = 360;
const MAX_ANSWERS: usize = 6;
const MAX_UNFIT: usize = 100;
// The addresses in an answer end after a few hours.
const FRESH: Duration = Duration::from_secs(3600);
// The time and the progress line move this often in a second.
const STEPS: f64 = 4.0;
const ABOVE_TIME: f32 = 10.0;

#[derive(Default)]
pub struct Previews {
    stage: Stage,
    // Newest last.
    answers: VecDeque<Answer>,
    // On their way, which goes on when the mouse has left.
    asked: Vec<SharedString>,
    // Can't start right away, or not without an ad.
    unfit: VecDeque<(SharedString, Instant)>,
    has_captions: bool,
    // Goes up when what is on its way isn't wanted any more.
    round: usize,
    is_frame_scheduled: bool,
}

struct Answer {
    video_id: SharedString,
    loaded: Rc<Loaded>,
    since: Instant,
}

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Waiting {
        _timer: Task<()>,
    },
    // The answer isn't there yet.
    Loading,
    Playing(Preview),
}

struct Preview {
    screen: Arc<Screen>,
    loaded: Rc<Loaded>,
    started: Instant,
    // YouTube has only just sent the addresses.
    is_new: bool,
    has_played: bool,
    is_muted: bool,
    captions: Rc<RefCell<Overlay>>,
    caption_load: Option<Task<()>>,
    // What the time and the progress line show.
    step: i64,
}

impl Drop for Preview {
    // The window's last picture can keep the playback alive.
    fn drop(&mut self) {
        self.screen.playback.stop();
    }
}

impl Preview {
    fn duration(&self) -> f64 {
        let known = self.screen.playback.status().duration;
        if known > 0.0 { known } else { self.loaded.player.duration }
    }

    fn has_picture(&self) -> bool {
        self.screen.playback.stats().width > 0
    }
}

impl Previews {
    pub fn forget(&mut self) {
        self.stage = Stage::Idle;
        self.round += 1;
        self.answers.clear();
        self.asked.clear();
        self.unfit.clear();
    }

    fn answer(&mut self, video_id: &str) -> Option<Rc<Loaded>> {
        self.answers.retain(|answer| answer.since.elapsed() < FRESH);
        let index = self.answers.iter().position(|answer| answer.video_id == video_id)?;
        let answer = self.answers.remove(index)?;
        let loaded = answer.loaded.clone();
        self.answers.push_back(answer);
        Some(loaded)
    }

    fn keep(&mut self, video_id: SharedString, loaded: Rc<Loaded>) {
        if self.answers.len() >= MAX_ANSWERS {
            self.answers.pop_front();
        }
        self.answers.push_back(Answer { video_id, loaded, since: Instant::now() });
    }

    fn give_up_on(&mut self, video_id: SharedString) {
        if self.unfit.len() >= MAX_UNFIT {
            self.unfit.pop_front();
        }
        self.unfit.push_back((video_id, Instant::now()));
    }

    fn is_unfit(&self, video_id: &SharedString) -> bool {
        self.unfit.iter().any(|(id, since)| id == video_id && since.elapsed() < FRESH)
    }
}

impl CardHover {
    fn may_play(&self, cx: &Context<Self>) -> bool {
        cx.global::<Settings>().plays_on_hover
            && !self.rest.is_on()
            && !cx.reduce_motion()
            && !self.player.read(cx).is_running()
    }

    pub(super) fn wait_for_preview(&mut self, video_id: SharedString, window: &Window, cx: &mut Context<Self>) {
        if !self.may_play(cx) || self.previews.is_unfit(&video_id) {
            return;
        }
        let timer = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(WAIT).await;
            let _ = this.update_in(cx, |this, window, cx| {
                // The page may have changed under a mouse that lies still.
                if this.is_under_mouse(window) && this.may_play(cx) {
                    this.load_preview(video_id, cx);
                } else {
                    this.previews.stage = Stage::Idle;
                }
            });
        });
        self.previews.stage = Stage::Waiting { _timer: timer };
    }

    fn load_preview(&mut self, video_id: SharedString, cx: &mut Context<Self>) {
        if let Some(loaded) = self.previews.answer(&video_id) {
            return self.play_preview(loaded, false, cx);
        }
        self.previews.stage = Stage::Loading;
        if self.previews.asked.contains(&video_id) {
            return;
        }
        self.previews.asked.push(video_id.clone());
        let (round, asked) = (self.previews.round, Instant::now());
        let backend = cx.global::<Backend>().clone();
        let (youtube, id) = (backend.youtube.clone(), video_id.clone());
        let load = backend.run(async move { Loaded::load_preview(&youtube, &id, ROWS).await });
        cx.spawn(async move |this, cx| {
            let loaded = load.await;
            let _ = this.update(cx, |this, cx| {
                if this.previews.round == round {
                    this.previews.asked.retain(|asked| *asked != video_id);
                    this.receive_preview(video_id, loaded, asked, cx);
                }
            });
        })
        .detach();
    }

    fn receive_preview(
        &mut self,
        video_id: SharedString,
        loaded: Result<Option<Loaded>>,
        asked: Instant,
        cx: &mut Context<Self>,
    ) {
        let is_wanted = matches!(self.previews.stage, Stage::Loading) && self.video_id() == Some(&video_id);
        match loaded {
            Ok(Some(loaded)) => {
                let loaded = Rc::new(loaded);
                self.previews.keep(video_id, loaded.clone());
                if is_wanted && self.may_play(cx) {
                    self.play_preview(loaded, true, cx);
                }
            }
            Ok(None) => self.previews.give_up_on(video_id),
            Err(error) => {
                log::log!(unless_offline(&error, Level::Warn), "the preview didn't load: {error:#}");
                match Fault::of(&error) {
                    Fault::Connection => {}
                    Fault::Video => self.previews.give_up_on(video_id),
                    Fault::Everything => self.rest.begin(asked),
                    Fault::Unclear => self.rest.on_break(&video_id, asked),
                }
            }
        }
    }

    fn play_preview(&mut self, loaded: Rc<Loaded>, is_new: bool, cx: &mut Context<Self>) {
        let options = Options { start: 0.0, playing: true, gain: 0.0, speed: 1.0 };
        match loaded.open(cx.global::<Backend>(), &options, None) {
            Ok(screen) => {
                let look = cx.global::<Settings>().captions.look.clone();
                self.previews.stage = Stage::Playing(Preview {
                    screen,
                    loaded,
                    started: Instant::now(),
                    is_new,
                    has_played: false,
                    is_muted: true,
                    captions: Rc::new(RefCell::new(Overlay::small(look))),
                    caption_load: None,
                    step: 0,
                });
                if self.previews.has_captions {
                    self.load_preview_captions(cx);
                }
            }
            Err(error) => {
                log::warn!("the preview didn't start: {error:#}");
                self.previews.stage = Stage::Idle;
            }
        }
        cx.notify();
    }

    pub(super) fn stop_preview(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.previews.stage, Stage::Idle) {
            self.previews.stage = Stage::Idle;
            cx.notify();
        }
    }

    pub(super) fn has_preview(&self) -> bool {
        !matches!(self.previews.stage, Stage::Idle)
    }

    pub(super) fn preview_position(&self) -> Option<f64> {
        match &self.previews.stage {
            Stage::Playing(preview) if preview.has_picture() => Some(preview.screen.playback.position()),
            _ => None,
        }
    }

    pub(super) fn preview_screen(&self) -> Option<Arc<Screen>> {
        match &self.previews.stage {
            Stage::Playing(preview) if preview.has_picture() => Some(preview.screen.clone()),
            _ => None,
        }
    }

    // Asks for the next frame for as long as something plays.
    pub(super) fn follow_preview(&mut self, window: &Window, cx: &Context<Self>) {
        if self.previews.is_frame_scheduled || !matches!(self.previews.stage, Stage::Playing(_)) {
            return;
        }
        self.previews.is_frame_scheduled = true;
        let this = cx.weak_entity();
        window.on_next_refresh(move |window, cx| {
            let _ = this.update(cx, |this, cx| this.on_preview_frame(window, cx));
        });
    }

    fn on_preview_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.previews.is_frame_scheduled = false;
        let is_in_sight = self.is_under_mouse(window);
        let Stage::Playing(preview) = &mut self.previews.stage else { return };
        let status = preview.screen.playback.status();
        if let Some(error) = &status.error {
            log::warn!("the preview stopped: {error}");
            let (started, is_new, has_played) = (preview.started, preview.is_new, preview.has_played);
            let is_refused = is_refused_stream(error);
            // Addresses end, and they're only good for the network that they were asked for from.
            self.previews.answers.clear();
            self.stop_preview(cx);
            let Some(video_id) = self.video_id().cloned() else { return };
            if !is_new {
                if is_in_sight && self.may_play(cx) {
                    self.load_preview(video_id, cx);
                }
            } else if is_refused && !has_played {
                self.rest.begin(started);
            } else {
                self.rest.on_break(&video_id, started);
            }
            return;
        }
        if !preview.has_played && status.position > 1.0 {
            preview.has_played = true;
            self.rest.on_played(preview.loaded.player.answered_at);
        }
        if !is_in_sight || status.phase == Phase::Ended || cx.reduce_motion() {
            return self.stop_preview(cx);
        }
        if preview.screen.playback.poll() {
            request_present(window);
        }
        let step = (status.position * STEPS) as i64;
        if preview.captions.borrow_mut().advance(status.position) || preview.step != step {
            preview.step = step;
            cx.notify();
        }
        self.follow_preview(window, cx);
    }

    fn toggle_sound(&mut self, cx: &mut Context<Self>) {
        let Stage::Playing(preview) = &mut self.previews.stage else { return };
        preview.is_muted = !preview.is_muted;
        let volume = if preview.is_muted { 0.0 } else { PlayerView::percent(cx) as f32 / 100.0 };
        preview.screen.playback.set_gain(volume * normalization(preview.loaded.audio.loudness_db));
        cx.notify();
    }

    fn toggle_preview_captions(&mut self, cx: &mut Context<Self>) {
        self.previews.has_captions = !self.previews.has_captions;
        if self.previews.has_captions {
            self.load_preview_captions(cx);
        } else if let Stage::Playing(preview) = &mut self.previews.stage {
            preview.caption_load = None;
            preview.captions.borrow_mut().set_captions(None);
        }
        cx.notify();
    }

    fn load_preview_captions(&mut self, cx: &mut Context<Self>) {
        let Stage::Playing(preview) = &mut self.previews.stage else { return };
        let player = &preview.loaded.player;
        let Some(track) = player.captions.default_for(preview.loaded.audio.track.as_deref()) else { return };
        let backend = cx.global::<Backend>();
        let (youtube, player, track) = (backend.youtube.clone(), player.clone(), track.clone());
        let load = backend.run(async move { youtube.captions(&player, &track, None).await });
        let overlay = preview.captions.clone();
        preview.caption_load = Some(cx.spawn(async move |this, cx| {
            let captions = load.await;
            let _ = this.update(cx, |this, cx| {
                match captions {
                    Ok(captions) => overlay.borrow_mut().set_captions(Some(Arc::new(captions))),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Warn), "the preview's captions didn't load: {error:#}");
                        this.previews.has_captions = false;
                        cx.emit(PageEvent::Notice("YouTube didn't send the captions for this video.".into()));
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn render_preview(&self, cx: &Context<Self>) -> Option<Div> {
        let Stage::Playing(preview) = &self.previews.stage else { return None };
        let (screen, stats) = (preview.screen.clone(), preview.screen.playback.stats());
        let has_picture = preview.has_picture();
        let picture = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let area = picture_in(bounds, &stats);
                let is_full = area == bounds;
                if has_picture && !is_full {
                    window.paint_quad(fill(bounds, black(1.0)).corner_radii(px(RADIUS)));
                }
                let corners = if is_full { Corners::all(px(RADIUS)) } else { Corners::default() };
                paint_video(window, area, corners, screen);
            },
        );
        let layer = div().absolute().inset_0().child(picture.absolute().inset_0());
        if !has_picture {
            return Some(layer);
        }
        let position = preview.screen.playback.position();
        let duration = preview.duration();
        let has_track = preview.loaded.player.captions.default_for(preview.loaded.audio.track.as_deref()).is_some();
        let sound = if preview.is_muted { Icon::VolumeOff } else { Icon::VolumeHigh };
        let buttons = div()
            .absolute()
            .top_1()
            .left_1()
            .flex()
            .flex_col()
            .gap_1()
            .child(picture_button("preview-sound", sound).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_sound(cx);
            })))
            .children(has_track.then(|| {
                picture_button("preview-captions", Icon::Captions)
                    .when(self.previews.has_captions, |button| {
                        button.child(div().absolute().left_1().right_1().bottom(px(3.0)).h(px(2.0)).bg(white(1.0)))
                    })
                    .relative()
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_preview_captions(cx);
                    }))
            }));
        let left = clock((duration - position).ceil());
        let time = div()
            .absolute()
            .right_2()
            .bottom_2()
            .px_1()
            .rounded(px(4.0))
            .bg(black(0.8))
            .text_color(white(1.0))
            .text_size(px(12.0))
            .line_height(px(18.0))
            .font_weight(FontWeight::MEDIUM)
            .child(left);
        let share = if duration > 0.0 { (position / duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
        Some(
            layer
                .child(captions_over(preview.captions.clone(), position, |_| px(ABOVE_TIME)))
                .child(div().absolute().inset_0().direction(Direction::LeftToRight).child(progress_bar(share, RADIUS)))
                .child(time)
                .child(buttons),
        )
    }
}
