use std::time::Instant;

use ferristube_backend::devices::seconds;
use ferristube_innertube::ShortLink;
use ferristube_link::{Phase as SharedPhase, Playback, Video, VideoId};
use ferristube_player::Phase;
use gpui::{App, Context, Entity};

use super::ShortsPage;
use super::short_view::{ShortView, Stage};
use crate::settings::Settings;

impl ShortsPage {
    fn open_short(&self) -> Option<&Entity<ShortView>> {
        self.current().filter(|_| self.is_open)
    }

    // Whether this Short is known to be one that everyone can see.
    pub fn is_public(&self, video_id: &str, cx: &App) -> bool {
        self.open_short().is_some_and(|short| short.read(cx).link.video_id == video_id && short.read(cx).is_public())
    }

    // What the paired devices see. Nothing while the page isn't open.
    pub fn shared_playback(&self, cx: &App) -> Option<Playback> {
        let short = self.open_short()?.read(cx);
        let id = VideoId::new(&short.link.video_id)?;
        let status = short.clip.as_ref().map(|clip| clip.playback().status());
        let phase = match (&short.stage, &status) {
            (Stage::Failed { .. }, _) => SharedPhase::Failed,
            (_, Some(status)) if status.error.is_some() => SharedPhase::Failed,
            _ if !short.is_playing() => SharedPhase::Paused,
            (_, Some(status)) if status.phase == Phase::Buffering => SharedPhase::Buffering,
            // One that has ended starts over.
            (_, Some(_)) => SharedPhase::Playing,
            (_, None) => SharedPhase::Buffering,
        };
        let length = short.clip.as_ref().map(|clip| clip.duration()).filter(|&length| length > 0.0);
        let settings = cx.global::<Settings>();
        Some(Playback {
            video: Video { id, is_short: true },
            phase,
            position: seconds(status.map_or(0.0, |status| status.position)),
            at: Instant::now(),
            length: length.map(seconds),
            speed: self.player.read(cx).speed() as f32,
            volume: (settings.volume * 100.0).round() as u8,
            is_muted: settings.is_muted,
            captions: None,
            quality: None,
            download: None,
        })
    }

    // Another device goes on with it. The view ends here.
    pub fn hand_over(&mut self, cx: &mut Context<Self>) -> Option<Playback> {
        let before = self.shared_playback(cx)?;
        let short = self.open_short()?.clone();
        short.update(cx, ShortView::hand_over);
        let after = self.shared_playback(cx)?;
        Some(Playback { phase: before.phase, position: after.position, ..after })
    }

    pub fn set_playing(&mut self, is_playing: bool, cx: &mut Context<Self>) {
        if let Some(short) = self.open_short().cloned() {
            short.update(cx, |short, cx| short.set_playing(is_playing, cx));
        }
    }

    pub fn seek(&mut self, position: f64, cx: &mut Context<Self>) {
        if let Some(short) = self.open_short().cloned() {
            short.update(cx, |short, cx| short.seek(position, cx));
        }
    }

    // Goes on with what another device played.
    pub fn go_on_with(&mut self, playback: &Playback, is_playing: bool, cx: &mut Context<Self>) {
        let position = playback.position.as_secs_f64();
        let link = ShortLink::from_id(playback.video.id.as_str());
        self.open(Some(link), cx);
        let speed = f64::from(playback.speed);
        self.player.update(cx, |player, cx| player.go_on_at(speed, cx));
        if let Some(short) = self.open_short().cloned() {
            short.update(cx, |short, cx| {
                short.start_at(position, cx);
                short.set_playing(is_playing, cx);
            });
        }
    }
}
