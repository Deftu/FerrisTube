use std::time::{Duration, Instant};

use ferristube_innertube::AdEvent;
use ferristube_wasm::Ask;
use gpui::{App, Context};

use super::view::{PlayerEvent, PlayerView, Stage};

// How long an extension leaves the player alone after the person has used it.
const HANDS_OFF: Duration = Duration::from_secs(10);

// What extensions have asked the player for, and what the person did last.
#[derive(Default)]
pub struct Asked {
    pressed: Option<Instant>,
    // By an extension. Only that can be undone by one.
    is_paused: bool,
}

impl Asked {
    pub fn on_press(&mut self) {
        *self = Self { pressed: Some(Instant::now()), is_paused: false };
    }

    // For another video.
    pub fn forget_video(&mut self) {
        self.is_paused = false;
    }

    fn was_just_pressed(&self) -> bool {
        self.pressed.is_some_and(|pressed| pressed.elapsed() < HANDS_OFF)
    }
}

// Extensions can take the sound away, beside the person's own choice in the settings.
#[derive(Default)]
pub struct Hush {
    // As something started.
    pub video: bool,
    pub ad: bool,
    is_asked: bool,
    // The person wants to hear this video.
    is_refused: bool,
}

impl PlayerView {
    // What the person does always wins, and what an extension asks for is never an error.
    pub(super) fn carry_out(&mut self, ask: Ask, cx: &mut Context<Self>) {
        // Extensions have nothing to do with downloads.
        if self.offline().is_some() {
            return;
        }
        let is_busy = self.asked.was_just_pressed() || self.progress.is_dragged();
        // An ad that has started runs as YouTube wants it.
        let is_video = matches!(self.stage, Stage::Video);
        match ask {
            Ask::SetMuted(true) => self.change_hush(|hush| hush.is_asked = true, cx),
            Ask::SetMuted(false) => {
                self.change_hush(|hush| (hush.is_asked, hush.video, hush.ad) = (false, false, false), cx);
            }
            Ask::Play if self.asked.is_paused => {
                self.asked.is_paused = false;
                self.play_or_pause(true, cx);
            }
            Ask::Pause if !is_busy && self.screen().is_some() && self.is_playing() => {
                self.play_or_pause(false, cx);
                self.asked.is_paused = true;
            }
            Ask::Seek(position) if !is_busy && is_video => self.jump_to(position, cx),
            Ask::Skip if !is_busy && is_video => cx.emit(PlayerEvent::Next),
            _ => {}
        }
    }

    fn change_hush(&mut self, change: impl FnOnce(&mut Hush), cx: &mut Context<Self>) {
        let was_silent = self.is_quiet(cx);
        change(&mut self.hush);
        self.apply_volume(cx);
        self.report_sound(was_silent, cx);
        cx.notify();
    }

    pub(super) fn report_sound(&self, was_silent: bool, cx: &App) {
        let is_silent = self.is_quiet(cx);
        if self.has_ad_started() && was_silent != is_silent {
            self.report_ad(if is_silent { AdEvent::Mute } else { AdEvent::Unmute });
        }
    }

    pub(super) fn is_hushed(&self) -> bool {
        self.hushes(if self.is_ad() { self.hush.ad } else { self.hush.video })
    }

    fn hushes(&self, is_started_so: bool) -> bool {
        !self.hush.is_refused && (self.hush.is_asked || is_started_so)
    }

    // The person has chosen a volume, which counts for the rest of the video.
    pub(super) fn refuse_hush(&mut self) {
        self.hush.is_refused |= self.is_hushed();
    }

    // Whether there is nothing to hear, whoever wanted that.
    pub(super) fn is_quiet(&self, cx: &App) -> bool {
        self.is_hushed() || Self::is_silent(cx)
    }

    // `is_started_so` is for what plays with this volume.
    pub(super) fn loudness(&self, is_started_so: bool, cx: &App) -> f32 {
        if self.hushes(is_started_so) { 0.0 } else { Self::volume(cx) }
    }
}
