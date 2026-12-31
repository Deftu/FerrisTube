use std::sync::Arc;
use std::time::Instant;

use ferristube_backend::devices::{
    Prepared, Wish, Wishes, catch_up, for_quality, seconds, shared_captions, shared_phase,
};
use ferristube_backend::{Rows, Screen};
use ferristube_innertube::{PlayState, Reports};
use ferristube_link::{CaptionId, Captions, Phase as SharedPhase, Playback, Video, VideoId};
use ferristube_player::Phase;
use ferristube_ui::captions::Captioned;
use gpui::{App, Context};

use super::audio_tracks::audio_wish;
use super::view::{PlayerView, Stage};
use crate::settings::Settings;

impl PlayerView {
    // What the paired devices see. Nothing while no video is open.
    pub fn shared_playback(&self, cx: &App) -> Option<Playback> {
        let id = VideoId::new(self.video_id.as_deref()?)?;
        let status = self.content.as_ref().map(|content| content.screen.playback.status());
        let phase = match &self.stage {
            Stage::Idle => return None,
            Stage::Loading if self.is_held_back => SharedPhase::Paused,
            // It waits for the person.
            Stage::Warned(_) => SharedPhase::Paused,
            Stage::Loading | Stage::Upcoming(_) => SharedPhase::Buffering,
            Stage::Ad => SharedPhase::Ad,
            Stage::Failed { .. } => SharedPhase::Failed,
            Stage::Video => shared_phase(status.as_ref()?),
        };
        let is_live = self.is_or_was_live();
        // Whoever goes on with a live stream joins it where it is now.
        let position = if is_live { 0.0 } else { status.as_ref().map_or(self.start, |status| status.position) };
        let length = self.content.as_ref().map(|content| content.player.duration).filter(|&length| length > 0.0);
        let captions = self.captions.choice().and_then(|choice| {
            shared_captions(&choice.track.id, choice.translation.as_ref().map(|(code, _)| code.as_str()))
        });
        let quality = self.content.as_ref().map(|content| content.qualities.wanted());
        let quality = quality.filter(|quality| quality.choice.is_some());
        let settings = cx.global::<Settings>();
        Some(Playback {
            video: Video { id, is_short: false },
            phase,
            position: seconds(position),
            at: Instant::now(),
            length: length.filter(|_| !is_live).map(seconds),
            speed: self.speed as f32,
            volume: (settings.volume * 100.0).round() as u8,
            is_muted: settings.is_muted || self.is_hushed(),
            captions,
            quality: quality.and_then(|quality| u16::try_from(quality.format.quality).ok()),
            download: self.shared_download(cx),
        })
    }

    // Another device goes on with it. The view ends here, and one that starts later is a new one.
    pub fn hand_over(&mut self, cx: &mut Context<Self>) -> Option<Playback> {
        let before = self.shared_playback(cx)?;
        let is_watched = before.phase == SharedPhase::Playing;
        self.pause(cx);
        self.end_view(is_watched);
        let after = self.shared_playback(cx)?;
        Some(Playback { phase: before.phase, position: after.position.max(before.position), ..after })
    }

    fn end_view(&mut self, is_watched: bool) {
        let rate = self.rate();
        let Some(content) = &mut self.content else { return };
        // The last seconds go into the closing report.
        let mut last = match is_watched {
            true => content.reports.update(content.screen.playback.position(), rate, PlayState::Playing),
            false => Vec::new(),
        };
        last.extend(content.reports.finish());
        content.reports = Reports::new(&content.player);
        for report in last {
            let youtube = self.backend.youtube.clone();
            self.backend.finish(async move { youtube.report(report).await });
        }
    }

    // How it would load a video that isn't open yet.
    pub fn wish(&self, cx: &App) -> Wish {
        let playback = &cx.global::<Settings>().playback;
        Wish {
            rows: playback.quality.map_or(Rows::Shown(self.rows), Rows::Chosen),
            hdr: self.hdr,
            av1: playback.av1,
            audio: audio_wish(None, cx),
            volume: Self::volume(cx),
        }
    }

    // The next one to open has loaded already, unless it's another one.
    pub fn open_next(&mut self, video_id: &str, prepared: Option<Prepared>) {
        self.prepared = prepared.map(|prepared| (video_id.to_owned(), prepared));
    }

    // Nothing while it plays. Whoever asks is about to move it.
    pub fn resting_screen(&mut self, cx: &mut Context<Self>) -> Option<Arc<Screen>> {
        let screen = self.content.as_ref()?.screen.clone();
        if !matches!(screen.playback.status().phase, Phase::Paused | Phase::Ended) {
            return None;
        }
        self.wake(cx);
        Some(screen)
    }

    pub fn catch_up(&mut self, playback: &Playback, cx: &mut Context<Self>) {
        let position = playback.position.as_secs_f64();
        match self.resting_screen(cx) {
            Some(screen) => {
                catch_up(&screen, playback);
                self.on_jump(position, cx);
            }
            None => self.seek(position, cx),
        }
    }

    // Whether the video is there already, so that it can go on without loading again.
    pub fn has_ready(&self, video_id: &str) -> bool {
        self.video_id.as_deref() == Some(video_id)
            && matches!(self.stage, Stage::Video)
            && self.status().is_some_and(|status| status.error.is_none())
    }

    // The rest of what another device handed over, once the video is open.
    pub fn go_on_with(&mut self, playback: &Playback, is_playing: bool, cx: &mut Context<Self>) {
        if !is_playing {
            self.pause(cx);
        }
        if playback.length.is_some() {
            self.go_on_at(f64::from(playback.speed), cx);
        }
        self.wishes = Wishes::of(playback);
        if matches!(self.stage, Stage::Video) {
            self.grant_quality(cx);
            self.grant_captions(cx);
        }
    }

    pub(super) fn grant_quality(&mut self, cx: &mut Context<Self>) {
        if let Some(height) = self.wishes.height.take() {
            self.show_height(Some(height), cx);
        }
    }

    pub(super) fn grant_captions(&mut self, cx: &mut Context<Self>) {
        if let Some(captions) = self.wishes.captions.take() {
            self.show_shared_captions(captions.as_ref(), cx);
        }
    }

    pub fn show_shared_captions(&mut self, captions: Option<&Captions>, cx: &mut Context<Self>) {
        let wanted = captions.map(|it| (it.track.as_str(), it.translated_to.as_ref().map(CaptionId::as_str)));
        self.show_captions(wanted, cx);
    }

    // None is for "Auto".
    pub fn show_height(&mut self, height: Option<u16>, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        self.set_quality(for_quality(&content.player, height), cx);
    }
}
