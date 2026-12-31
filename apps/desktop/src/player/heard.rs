use std::sync::Arc;

use anyhow::Result;
use ferristube_backend::Screen;
use ferristube_innertube::Captions;
use ferristube_player::Phase;
use ferristube_wasm::{Availability, PlayState};
use gpui::App;

use super::view::{PlayerView, Stage};
use crate::user_extensions::{Heard, UserExtensions};

// What extensions can see of the video.
pub struct Sight<'a> {
    pub availability: Availability,
    // Neither private nor unlisted. Each extension needs to be allowed to see one that isn't.
    pub is_public: bool,
    pub screen: Option<&'a Arc<Screen>>,
}

impl Default for Sight<'_> {
    fn default() -> Self {
        Self { availability: Availability::Nothing, is_public: false, screen: None }
    }
}

impl PlayerView {
    // Nothing until the page says whether the video is public, and never anything about a download.
    pub fn heard(&self) -> Option<Heard<'_>> {
        let content = self.content.as_ref().filter(|_| self.offline().is_none())?;
        let is_public = self.facts.is_public?;
        let player = &content.player;
        let status = content.screen.playback.status();
        let state = match (&self.stage, status.phase) {
            // The video waits behind it, and an ad is nobody's business. One after the video doesn't bring it back.
            (Stage::Ad, Phase::Ended) => PlayState::Ended,
            (Stage::Ad, _) => PlayState::Paused,
            (Stage::Video, _) if status.error.is_some() => PlayState::Paused,
            (Stage::Video, Phase::Playing) => PlayState::Playing,
            (Stage::Video, Phase::Paused) => PlayState::Paused,
            (Stage::Video, Phase::Ended) => PlayState::Ended,
            (Stage::Video, Phase::Buffering) => PlayState::Loading,
            _ => return None,
        };
        // From the video itself. What is on screen can be an ad, which has a length of its own.
        let is_live = content.live.is_some() && status.live.as_ref().map_or(player.is_live(), |live| !live.is_over);
        let length = if status.duration > 0.0 { status.duration } else { player.duration };
        Some(Heard {
            video_id: &player.video_id,
            title: &player.title,
            channel: self.facts.channel.as_ref(),
            length: Some(length).filter(|&length| length > 0.0 && !is_live),
            is_live,
            is_public,
            state,
            position: status.position,
            speed: self.rate(),
            chapters: &self.facts.chapters,
            description: &self.facts.description,
            published: self.facts.published.as_ref(),
        })
    }

    // The picture that extensions may see, and whether anybody sees it now. Nothing until the page says whether the
    // video is public, and never one of an ad or a download. Ads count as if the video was still there, because nobody
    // may hear of them.
    pub fn sight(&self) -> Sight<'_> {
        let content = self.content.as_ref().filter(|_| self.offline().is_none());
        let Some((content, is_public)) = content.zip(self.facts.is_public) else { return Sight::default() };
        let playback = &content.screen.playback;
        let availability = if !playback.can_be_watched() {
            Availability::Unsupported
        } else if playback.is_sphere() {
            Availability::Nothing
        } else {
            Availability::Ready
        };
        // The video is paused behind an ad, so nobody looks at it. Closing the eyes would start them anew afterwards,
        // which an ordinary pause doesn't do.
        let is_there = matches!(self.stage, Stage::Video | Stage::Ad);
        let is_on_screen = is_there && (self.is_window_visible || self.is_pip());
        let screen = (is_on_screen && availability == Availability::Ready).then_some(&content.screen);
        Sight { availability, is_public, screen }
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
