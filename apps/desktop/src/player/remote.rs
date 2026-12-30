use std::time::{Duration, Instant};

use ferristube_innertube::{PlayState, Reports, VideoFormat};
use ferristube_link::{CaptionId, Captions, Phase as SharedPhase, Playback, Video, VideoId};
use ferristube_player::Phase;
use gpui::{App, Context};

use super::view::{PlayerView, Stage};
use crate::settings::Settings;

// What came with a video from another device and has to wait until it has loaded.
#[derive(Default)]
pub struct Wishes {
    // None inside is for no captions.
    captions: Option<Option<Captions>>,
    height: Option<u16>,
}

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
            Stage::Video => match status.as_ref()? {
                status if status.error.is_some() => SharedPhase::Failed,
                status => match status.phase {
                    Phase::Playing => SharedPhase::Playing,
                    Phase::Paused => SharedPhase::Paused,
                    Phase::Buffering => SharedPhase::Buffering,
                    Phase::Ended => SharedPhase::Ended,
                },
            },
        };
        let is_live = self.is_or_was_live();
        // Whoever goes on with a live stream joins it where it is now.
        let position = if is_live { 0.0 } else { status.as_ref().map_or(self.start, |status| status.position) };
        let length = self.content.as_ref().map(|content| content.player.duration).filter(|&length| length > 0.0);
        let captions = self.captions.choice().and_then(|choice| {
            let translated_to = match &choice.translation {
                Some((code, _)) => Some(CaptionId::new(code)?),
                None => None,
            };
            Some(Captions { track: CaptionId::new(&choice.track.id)?, translated_to })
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
            is_muted: settings.is_muted,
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
        self.wishes = Wishes { captions: Some(playback.captions.clone()), height: playback.quality };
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
        let format = height.and_then(|height| VideoFormat::best_for(&content.player.videos, height.into()));
        self.set_quality(format.map(|format| format.label.clone()), cx);
    }
}

pub fn seconds(seconds: f64) -> Duration {
    Duration::try_from_secs_f64(seconds).unwrap_or_default()
}
