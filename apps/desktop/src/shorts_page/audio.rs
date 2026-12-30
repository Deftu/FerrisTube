use std::sync::Arc;

use ferristube_backend::location;
use ferristube_innertube::AudioTrack;
use gpui::{Context, SharedString};

use super::short_view::ShortView;
use crate::player::{Captioned, PlayerView, sound_of};

impl ShortView {
    // Empty if there is nothing to choose from.
    pub(super) fn audio_tracks(&self) -> &[AudioTrack] {
        let tracks = self.clip.as_ref().map_or(&[][..], |clip| &clip.player.audio_tracks);
        if tracks.len() > 1 { tracks } else { &[] }
    }

    // The one that was picked, even if it's still loading.
    pub(super) fn audio_track(&self) -> Option<&str> {
        let current = || self.clip.as_ref()?.audio.track.as_deref();
        self.picked_audio.as_deref().or_else(current)
    }

    pub(super) fn audio_track_name(&self) -> SharedString {
        let current = self.audio_track();
        let track = self.audio_tracks().iter().find(|track| Some(&*track.id) == current);
        track.map(|track| track.name.clone()).unwrap_or_default().into()
    }

    pub(super) fn pick_audio_track(&mut self, track: Arc<str>, cx: &mut Context<Self>) {
        let Some(clip) = self.clip.as_ref().filter(|_| self.audio_track() != Some(&*track)) else { return };
        let Some(format) = sound_of(&clip.player, Some(&track), cx).cloned() else { return };
        let (youtube, player, wanted) = (self.backend.youtube.clone(), clip.player.clone(), format.clone());
        let load = self.backend.run(async move { youtube.audio_stream(&player, &wanted).await });
        self.picked_audio = Some(track);
        self.audio_load = Some(cx.spawn(async move |this, cx| {
            let stream = load.await;
            let _ = this.update(cx, |this, cx| {
                match (stream, &mut this.clip) {
                    (Ok(stream), Some(clip)) => clip.set_audio(location(stream), format, PlayerView::volume(cx)),
                    (Err(error), _) => {
                        log::warn!("the sound didn't change: {error:#}");
                        this.picked_audio = None;
                        this.follow_audio_track(cx);
                        this.tell("The audio track couldn't be changed. Try again.", cx);
                    }
                    _ => {}
                }
                this.wake(cx);
            });
        }));
        self.follow_audio_track(cx);
    }
}
