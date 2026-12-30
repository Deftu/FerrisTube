use std::ops::Range;
use std::time::{Duration, Instant};

use ferristube_player::{LiveStatus, Phase, Status};
use gpui::Context;

use super::view::{PlayerView, Stage};
use crate::discord::Moment;

// Shorter waits are only the network.
const STALL: Duration = Duration::from_secs(4);

// What a tick can change about a live stream.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LiveLook {
    is_at_edge: bool,
    can_seek: bool,
    is_stalled: bool,
}

impl PlayerView {
    // Also before the stream has told where it is. False once it's over.
    pub fn is_live(&self) -> bool {
        let (Stage::Video, Some(content)) = (&self.stage, &self.content) else { return false };
        if content.live.is_none() {
            return false;
        }
        content.screen.playback.status().live.map_or(content.player.is_live(), |live| !live.is_over)
    }

    // Of the video itself, also while an ad plays.
    pub fn position(&self, video_id: &str) -> Option<f64> {
        let content = self.content.as_ref().filter(|content| content.player.video_id == video_id)?;
        Some(content.screen.playback.position())
    }

    pub(super) fn is_or_was_live(&self) -> bool {
        self.content.as_ref().is_some_and(|content| content.live.is_some())
    }

    // They belong to the finished video, and a stream's times are different.
    pub(super) fn load_segments_unless_live(&mut self, cx: &mut Context<Self>) {
        if !self.is_or_was_live() {
            self.load_segments(cx);
        }
    }

    fn live_status(&self) -> Option<LiveStatus> {
        self.status()?.live.filter(|live| !live.is_over)
    }

    // What the progress bar covers.
    pub(super) fn span(&self) -> Range<f64> {
        match self.status().and_then(|status| status.live) {
            Some(live) => live.seekable.start..live.seekable.end.max(live.seekable.start),
            None => 0.0..self.duration(),
        }
    }

    pub(super) fn has_progress_bar(&self) -> bool {
        !self.is_live() || self.live_status().is_some_and(|live| live.can_seek)
    }

    // Nothing if it can't go anywhere.
    pub(super) fn reachable(&self, position: f64) -> Option<f64> {
        if !self.is_live() {
            return Some(position);
        }
        let live = self.live_status().filter(|live| live.can_seek)?;
        Some(position.max(live.seekable.start))
    }

    pub(super) fn can_jump(&self, is_forward: bool) -> bool {
        !self.is_live() || self.live_status().is_some_and(|live| live.can_seek && !(is_forward && live.is_at_edge))
    }

    pub fn go_live(&mut self, cx: &mut Context<Self>) {
        if let Some(content) = self.content.as_ref().filter(|_| self.is_live()) {
            content.screen.playback.go_live();
            content.screen.playback.play();
            self.wake(cx);
        }
    }

    // Loading it again shouldn't leave the live edge.
    pub(super) fn place_to_reload(&self) -> Option<f64> {
        let position = self.content.as_ref()?.screen.playback.position();
        let is_behind = self.live_status().is_some_and(|live| live.can_seek && !live.is_at_edge);
        Some(if self.is_live() && !is_behind { 0.0 } else { position })
    }

    // As old as the stream is, wherever the person watches it.
    pub(super) fn live_moment(&self) -> Option<Moment> {
        let live = self.live_status()?;
        Some(Moment { position: live.edge, speed: 1.0, duration: 0.0 })
    }

    pub(super) fn note_stall(&mut self, status: Option<&Status>) {
        let is_waiting = self.is_live() && status.is_some_and(|status| status.phase == Phase::Buffering);
        self.waits_since = is_waiting.then(|| self.waits_since.unwrap_or_else(Instant::now));
    }

    pub(super) fn is_stalled(&self) -> bool {
        self.waits_since.is_some_and(|since| since.elapsed() >= STALL)
    }

    pub(super) fn live_look(&self) -> Option<LiveLook> {
        let live = self.live_status()?;
        Some(LiveLook { is_at_edge: live.is_at_edge, can_seek: live.can_seek, is_stalled: self.is_stalled() })
    }
}
