use std::time::Instant;

use ferristube_backend::devices::seconds;
use ferristube_link::{Phase as SharedPhase, Playback, Video, VideoId};
use ferristube_player::Phase;
use gpui::{App, Context, Entity};

use super::ShortsPage;
use super::short::Short;
use crate::listening::Why;

const FULL_VOLUME: u8 = 100;

impl ShortsPage {
    fn shown_short(&self) -> Option<&Entity<Short>> {
        self.current().filter(|_| self.is_shown)
    }

    // What the computers see. Nothing while the page isn't the one on top.
    pub fn shared_playback(&self, cx: &App) -> Option<Playback> {
        let short = self.shown_short()?.read(cx);
        let status = short.clip.as_ref().map(|clip| clip.playback().status());
        let phase = match &status {
            _ if short.trouble.is_some() => SharedPhase::Failed,
            Some(status) if status.error.is_some() => SharedPhase::Failed,
            _ if !short.is_playing() => SharedPhase::Paused,
            Some(status) if status.phase == Phase::Buffering => SharedPhase::Buffering,
            // One that has ended starts over.
            Some(_) => SharedPhase::Playing,
            None => SharedPhase::Buffering,
        };
        Some(Playback {
            video: Video { id: VideoId::new(&short.id)?, is_short: true },
            phase,
            position: seconds(short.position()),
            at: Instant::now(),
            length: Some(short.duration()).filter(|length| *length > 0.0).map(seconds),
            speed: short.speed() as f32,
            volume: FULL_VOLUME,
            is_muted: false,
            captions: None,
            quality: None,
            download: None,
        })
    }

    // A computer goes on with it. The view ends here.
    pub fn hand_over(&mut self, cx: &mut Context<Self>) -> Option<Playback> {
        let before = self.shared_playback(cx)?;
        self.air.update(cx, |air, _| air.note(Why::Other));
        self.shown_short()?.clone().update(cx, Short::end_view);
        let after = self.shared_playback(cx)?;
        Some(Playback { phase: before.phase, position: after.position, ..after })
    }

    pub fn set_playing(&mut self, is_playing: bool, cx: &mut Context<Self>) {
        if let Some(short) = self.shown_short().cloned() {
            short.update(cx, |short, cx| short.set_playing(is_playing, cx));
        }
    }

    pub fn seek(&mut self, position: f64, cx: &mut Context<Self>) {
        if let Some(short) = self.shown_short().cloned() {
            short.update(cx, |short, cx| short.seek(position, cx));
        }
    }

    pub fn go(&mut self, by: i32, cx: &mut Context<Self>) {
        self.step(by, 0.0, cx);
    }

    // For a page that is about to be shown, with what a computer has stopped.
    pub fn go_on_with(&mut self, playback: &Playback, cx: &mut Context<Self>) {
        let is_playing = !matches!(playback.phase, SharedPhase::Paused | SharedPhase::Ended);
        let position = playback.position.as_secs_f64();
        if let Some(short) = self.current().cloned() {
            short.update(cx, |short, cx| short.go_on_at(position, is_playing, cx));
        }
    }
}
