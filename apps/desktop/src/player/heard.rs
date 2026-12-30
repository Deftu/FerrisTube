use anyhow::Result;
use ferristube_innertube::Captions;
use ferristube_player::Phase;
use ferristube_wasm::PlayState;
use gpui::App;

use super::view::{PlayerView, Stage};
use crate::user_extensions::{Heard, UserExtensions};

impl PlayerView {
    // Nothing until the page says whether the video is public, and never anything about a download.
    pub fn heard(&self) -> Option<Heard<'_>> {
        let content = self.content.as_ref().filter(|_| self.offline().is_none())?;
        let is_public = self.facts.is_public?;
        let player = &content.player;
        let status = content.screen.playback.status();
        let state = match (&self.stage, status.phase) {
            // The video waits behind it, and an ad is nobody's business.
            (Stage::Ad, _) => PlayState::Paused,
            (Stage::Video, _) if status.error.is_some() => PlayState::Paused,
            (Stage::Video, Phase::Playing) => PlayState::Playing,
            (Stage::Video, Phase::Paused) => PlayState::Paused,
            (Stage::Video, Phase::Ended) => PlayState::Ended,
            (Stage::Video, Phase::Buffering) => PlayState::Loading,
            _ => return None,
        };
        let is_live = self.is_live();
        Some(Heard {
            video_id: &player.video_id,
            title: &player.title,
            channel: self.facts.channel.as_ref(),
            length: Some(self.duration()).filter(|&length| length > 0.0 && !is_live),
            is_live,
            is_public,
            state,
            position: status.position,
            speed: self.rate(),
            chapters: &self.facts.chapters,
        })
    }

    pub(super) fn pass_to_extensions(&self, position: f64, cx: &App) {
        UserExtensions::get(cx).pass(position);
    }

    // The ones a person would get, whether or not they show. Nothing if the video has none.
    pub fn load_captions_for(
        &self,
        video_id: &str,
        cx: &App,
    ) -> Option<impl Future<Output = Result<Captions>> + use<>> {
        let content = self.content.as_ref().filter(|content| content.player.video_id == video_id)?;
        let track = self.default_caption_track(cx)?;
        let (youtube, player) = (self.backend.youtube.clone(), content.player.clone());
        Some(self.backend.run(async move { youtube.captions(&player, &track, None).await }))
    }
}
