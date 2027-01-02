use std::time::{Duration, Instant};

use ferristube_innertube::AdEvent;
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_wasm::Ask;
use gpui::Context;

use super::{Player, Stage};
use crate::sheet::Entry;
use crate::user_extensions::UserExtensionEvent;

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

// Extensions can take the sound away.
#[derive(Default)]
pub struct Hush {
    // As something started.
    pub video: bool,
    pub ad: bool,
    is_asked: bool,
    // The person wants to hear this video.
    is_refused: bool,
}

impl Player {
    pub(super) fn on_extensions(&mut self, event: &UserExtensionEvent, cx: &mut Context<Self>) {
        match event {
            UserExtensionEvent::Asked(ask) => self.carry_out(*ask, cx),
            // Somebody pressed a time that an extension shows.
            UserExtensionEvent::GoTo(position) => {
                self.leave_precise(cx);
                self.seek(*position, cx);
            }
            UserExtensionEvent::Notice(_) => {}
        }
    }

    // What the person does always wins, and what an extension asks for is never an error.
    fn carry_out(&mut self, ask: Ask, cx: &mut Context<Self>) {
        // Extensions have nothing to do with downloads.
        if self.is_saved() || self.video.is_none() {
            return;
        }
        let is_busy = self.asked.was_just_pressed() || self.sought.is_some() || self.is_precise() || self.is_fast();
        // An ad that has started runs as YouTube wants it.
        let is_video = matches!(self.stage, Stage::Video);
        // Nothing starts where nobody sees the app, unless the person wants that.
        let can_start = self.is_visible || self.goes_on_unseen(cx);
        match ask {
            Ask::SetMuted(true) => self.change_hush(|hush| hush.is_asked = true, cx),
            Ask::SetMuted(false) => {
                self.change_hush(|hush| (hush.is_asked, hush.video, hush.ad) = (false, false, false), cx);
            }
            Ask::Play if self.asked.is_paused && can_start => {
                self.asked.is_paused = false;
                self.start_or_pause(true, cx);
            }
            Ask::Pause if !is_busy && self.screen().is_some() && self.is_playing() => {
                self.start_or_pause(false, cx);
                self.asked.is_paused = true;
            }
            Ask::Seek(position) if !is_busy && is_video => self.move_to(position, cx),
            Ask::Skip if !is_busy && is_video && can_start => self.play_next(cx),
            _ => {}
        }
    }

    fn change_hush(&mut self, change: impl FnOnce(&mut Hush), cx: &mut Context<Self>) {
        let was_silent = self.is_hushed();
        change(&mut self.hush);
        self.apply_boost();
        if let Some(ad) = &self.ads.current
            && let Some(screen) = &ad.screen
        {
            screen.playback.set_gain(self.loudness(self.hush.ad) * ad.normalization);
        }
        let is_silent = self.is_hushed();
        let has_ad_started = self.ads.current.as_ref().is_some_and(|ad| ad.has_started);
        if has_ad_started && was_silent != is_silent {
            self.report_ad(if is_silent { AdEvent::Mute } else { AdEvent::Unmute });
        }
        cx.notify();
    }

    fn is_hushed(&self) -> bool {
        self.hushes(if matches!(self.stage, Stage::Ad) { self.hush.ad } else { self.hush.video })
    }

    fn hushes(&self, is_started_so: bool) -> bool {
        !self.hush.is_refused && (self.hush.is_asked || is_started_so)
    }

    // `is_started_so` is for what plays with this.
    pub(super) fn loudness(&self, is_started_so: bool) -> f32 {
        if self.hushes(is_started_so) { 0.0 } else { 1.0 }
    }

    // The phone's own buttons can't bring back what an extension took. It counts for the rest of the video.
    pub(super) fn hush_entry(&self, cx: &Context<Self>) -> Option<Entry> {
        self.is_hushed().then(|| {
            let unmute = Self::act(cx, |this, cx| this.change_hush(|hush| hush.is_refused = true, cx));
            Entry::new(Icon::VolumeOff, text::player::UNMUTE.get(), unmute)
                .set_to(text::player::MUTED_BY_EXTENSION.get())
        })
    }
}
