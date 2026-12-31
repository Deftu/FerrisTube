use std::sync::Arc;

use ferristube_backend::{location, normalization};
use ferristube_innertube::{AudioFormat, AudioTaste, AudioTrack};
use ferristube_ui::captions::Captioned;
use gpui::Context;

use super::{Content, Player, PlayerEvent};
use crate::settings::Settings;

// In percent. More only makes the limiter work harder, without sounding louder.
pub const BOOSTS: [u32; 5] = [100, 125, 150, 200, 300];

// What a setting goes back to, if the sound that it asked for didn't load.
type Undo = fn(&mut Settings, AudioTaste);
const NOTHING: Undo = |_, _| {};

impl Player {
    // The one that was picked, even if it's still loading.
    pub(super) fn audio_track(&self) -> Option<&str> {
        let current = || self.content.as_ref()?.audio.track.as_deref();
        self.picked_audio.as_deref().or_else(current)
    }

    // Empty if there is nothing to choose.
    pub(super) fn audio_tracks(&self) -> &[AudioTrack] {
        let tracks = self.content.as_ref().map_or(&[][..], |content| &content.found.audio_tracks);
        if tracks.len() > 1 { tracks } else { &[] }
    }

    pub(super) fn pick_audio_track(&mut self, track: Arc<str>, cx: &mut Context<Self>) {
        if self.audio_track() != Some(&*track) {
            self.picked_audio = Some(track);
            self.load_audio("The audio track couldn't be changed. Try again.", NOTHING, cx);
            self.follow_audio_track(cx);
        }
    }

    // Instead of a dub that YouTube made and picked. It also goes for the video that plays.
    pub(super) fn toggle_original_audio(&mut self, cx: &mut Context<Self>) {
        let change = |settings: &mut Settings| {
            settings.playback.prefers_original_audio = !settings.playback.prefers_original_audio;
        };
        Settings::change(change, cx);
        self.picked_audio = None;
        let wish = self.audio_wish(cx);
        let track = |content: &Content| wish.choose(&content.found).map(|format| format.track.clone());
        let is_new = self.content.as_ref().is_some_and(|content| track(content) != Some(content.audio.track.clone()));
        if is_new {
            self.load_audio("The audio track couldn't be changed. Try again.", NOTHING, cx);
            self.follow_audio_track(cx);
        }
    }

    fn has_both(&self, is_one: fn(&AudioFormat) -> bool) -> bool {
        self.content.as_ref().is_some_and(|content| AudioFormat::has_both(&content.found.audios, is_one))
    }

    pub(super) fn has_stable_volume(&self) -> bool {
        self.has_both(|format| format.is_stable_volume)
    }

    pub(super) fn toggle_stable_volume(&mut self, cx: &mut Context<Self>) {
        Settings::change(|settings| settings.stable_volume = !settings.stable_volume, cx);
        let undo: Undo = |settings, kept| settings.stable_volume = kept.stable_volume;
        self.load_audio("Stable volume couldn't be changed. Try again.", undo, cx);
    }

    // Only some videos come with it.
    pub(super) fn has_voice_boost(&self) -> bool {
        self.has_both(|format| format.is_voice_boost)
    }

    pub(super) fn toggle_voice_boost(&mut self, cx: &mut Context<Self>) {
        Settings::change(|settings| settings.voice_boost = !settings.voice_boost, cx);
        let undo: Undo = |settings, kept| settings.voice_boost = kept.voice_boost;
        self.load_audio("Voice boost couldn't be changed. Try again.", undo, cx);
    }

    // The position, the speed and whether it's paused belong to the playback, which stays.
    fn load_audio(&mut self, trouble: &'static str, undo: Undo, cx: &mut Context<Self>) {
        let wish = self.audio_wish(cx);
        let Some(content) = &self.content else { return };
        let Some(format) = wish.choose(&content.found).cloned() else { return };
        let (youtube, found, audio) = (self.backend.youtube.clone(), content.found.clone(), format.clone());
        let load = self.backend.run(async move { youtube.audio_stream(&found, &audio).await });
        self.audio_load = Some(cx.spawn(async move |this, cx| {
            let stream = load.await;
            let _ = this.update(cx, |this, cx| {
                match (stream, &mut this.content) {
                    (Ok(stream), Some(content)) => {
                        content.screen.playback.set_audio(location(stream));
                        content.audio = format;
                    }
                    (Err(error), Some(content)) => {
                        log::warn!("the sound didn't change: {error:#}");
                        let kept = content.audio.taste();
                        this.picked_audio.clone_from(&content.audio.track);
                        Settings::change(|settings| undo(settings, kept), cx);
                        this.follow_audio_track(cx);
                        cx.emit(PlayerEvent::Say(trouble.into()));
                    }
                    _ => {}
                }
                this.apply_boost();
                this.wake(cx);
            });
        }));
        cx.notify();
    }

    // For this video only.
    pub(super) fn set_boost(&mut self, percent: u32, cx: &mut Context<Self>) {
        self.boost = percent;
        self.apply_boost();
        cx.notify();
    }

    pub(super) fn apply_boost(&self) {
        if let Some(content) = &self.content {
            #[expect(clippy::cast_precision_loss, reason = "it's 300 at most")]
            let boost = self.boost as f32 / 100.0;
            content
                .screen
                .playback
                .set_gain(self.loudness(self.hush.video) * boost * normalization(content.audio.loudness_db));
        }
    }
}
