use std::sync::Arc;

use ferristube_innertube::{AudioFormat, AudioTaste, AudioTrack, Player};
use gpui::{App, Context};

use super::caption_track::Captioned;
use super::screen::location;
use super::view::{PlayerEvent, PlayerView};
use crate::settings::Settings;

// What decides which sound a video starts with.
#[derive(Clone, Debug, Default)]
pub struct AudioWish {
    pub taste: AudioTaste,
    pub prefers_original: bool,
    // The id of a track that was picked by hand.
    pub track: Option<Arc<str>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AudioChange {
    Track,
    StableVolume,
    VoiceBoost,
}

// The one with the track, or the usual one, that fits the person's settings.
pub fn sound_of<'a>(player: &'a Player, track: Option<&str>, cx: &App) -> Option<&'a AudioFormat> {
    let taste = cx.global::<Settings>().taste();
    match track {
        Some(track) => AudioFormat::best_of_track(&player.audios, track, taste),
        None => AudioFormat::best(&player.audios, taste),
    }
}

impl AudioWish {
    pub fn new(track: Option<Arc<str>>, cx: &App) -> Self {
        let settings = cx.global::<Settings>();
        Self { taste: settings.taste(), prefers_original: settings.playback.prefers_original_audio, track }
    }

    pub fn choose<'a>(&self, player: &'a Player) -> Option<&'a AudioFormat> {
        let tracks = &player.audio_tracks;
        let default = tracks.iter().find(|track| track.is_default);
        let is_dubbed = default.is_some_and(|track| track.is_auto_dubbed);
        let original = tracks.iter().find(|track| self.prefers_original && is_dubbed && track.is_original);
        let picked = tracks.iter().find(|track| self.track.as_ref() == Some(&track.id));
        let of_track = |track: &AudioTrack| AudioFormat::best_of_track(&player.audios, &track.id, self.taste);
        let track = picked.or(original).or(default);
        track.and_then(of_track).or_else(|| AudioFormat::best(&player.audios, self.taste))
    }
}

impl PlayerView {
    pub(super) fn audio_wish(&self, cx: &Context<Self>) -> AudioWish {
        AudioWish::new(self.picked_audio.clone(), cx)
    }

    // The one that was picked, even if it's still loading.
    pub(super) fn audio_track(&self) -> Option<&str> {
        let current = || self.content.as_ref()?.audio.track.as_deref();
        self.picked_audio.as_deref().or_else(current)
    }

    pub(super) fn audio_tracks(&self) -> &[AudioTrack] {
        let tracks = self.content.as_ref().map_or(&[][..], |content| &content.player.audio_tracks);
        if tracks.len() > 1 { tracks } else { &[] }
    }

    pub(super) fn pick_audio_track(&mut self, track: Arc<str>, cx: &mut Context<Self>) {
        if self.audio_track() != Some(&*track) {
            self.picked_audio = Some(track);
            self.load_audio(AudioChange::Track, cx);
            self.follow_audio_track(cx);
        }
    }

    pub(super) fn has_stable_volume(&self) -> bool {
        let audios = self.content.as_ref().map_or(&[][..], |content| &content.player.audios);
        audios.iter().any(|format| format.is_stable_volume) && audios.iter().any(|format| !format.is_stable_volume)
    }

    pub(super) fn toggle_stable_volume(&mut self, cx: &mut Context<Self>) {
        let settings = cx.global_mut::<Settings>();
        settings.stable_volume = !settings.stable_volume;
        self.save_settings(cx);
        self.load_audio(AudioChange::StableVolume, cx);
    }

    // Only some videos come with it.
    pub(super) fn has_voice_boost(&self) -> bool {
        let audios = self.content.as_ref().map_or(&[][..], |content| &content.player.audios);
        audios.iter().any(|format| format.is_voice_boost) && audios.iter().any(|format| !format.is_voice_boost)
    }

    pub(super) fn toggle_voice_boost(&mut self, cx: &mut Context<Self>) {
        let settings = cx.global_mut::<Settings>();
        settings.voice_boost = !settings.voice_boost;
        self.save_settings(cx);
        self.load_audio(AudioChange::VoiceBoost, cx);
    }

    // For settings that were changed already.
    pub(super) fn follow_taste(&mut self, cx: &mut Context<Self>) {
        let taste = cx.global::<Settings>().taste();
        let Some(now) = self.content.as_ref().map(|content| content.audio.taste()) else { return };
        if self.has_voice_boost() && now.voice_boost != taste.voice_boost {
            self.load_audio(AudioChange::VoiceBoost, cx);
        } else if self.has_stable_volume() && now.stable_volume != taste.stable_volume {
            self.load_audio(AudioChange::StableVolume, cx);
        }
    }

    // The position, the speed and whether it's paused belong to the playback, which stays.
    fn load_audio(&mut self, change: AudioChange, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        let taste = cx.global::<Settings>().taste();
        let Some(format) = sound_of(&content.player, self.audio_track(), cx).cloned() else { return };
        let (youtube, player, audio) = (self.backend.youtube.clone(), content.player.clone(), format.clone());
        let load = self.backend.run(async move { youtube.audio_stream(&player, &audio).await });
        self.audio_load = Some(cx.spawn(async move |this, cx| {
            let stream = load.await;
            let _ = this.update(cx, |this, cx| {
                match (stream, &mut this.content) {
                    (Ok(stream), Some(content)) => {
                        content.screen.playback.set_audio(location(stream));
                        content.audio = format;
                    }
                    (Err(error), _) => {
                        log::warn!("the sound didn't change: {error:#}");
                        this.on_failed_audio(change, taste, cx);
                    }
                    _ => {}
                }
                this.apply_volume(cx);
                this.wake(cx);
            });
        }));
        cx.notify();
    }

    fn on_failed_audio(&mut self, change: AudioChange, taste: AudioTaste, cx: &mut Context<Self>) {
        let message = match change {
            AudioChange::Track => "The audio track couldn't be changed. Try again.",
            AudioChange::StableVolume => {
                cx.global_mut::<Settings>().stable_volume = !taste.stable_volume;
                self.save_settings(cx);
                "Stable volume couldn't be changed. Try again."
            }
            AudioChange::VoiceBoost => {
                cx.global_mut::<Settings>().voice_boost = !taste.voice_boost;
                self.save_settings(cx);
                "Voice boost couldn't be changed. Try again."
            }
        };
        let kept = self.content.as_ref().and_then(|content| content.audio.track.clone());
        if self.picked_audio != kept {
            self.picked_audio = self.picked_audio.is_some().then_some(kept).flatten();
            self.follow_audio_track(cx);
        }
        cx.emit(PlayerEvent::Notice(message.into()));
    }
}
