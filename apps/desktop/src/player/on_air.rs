use ferristube_player::Phase;
use gpui::Context;

use super::view::{PlayerView, Stage};
use crate::media_controls::{Airing, OnAir};

impl PlayerView {
    // For the system's media controls.
    pub fn on_air(&self) -> OnAir<'_> {
        let is_ad = self.is_ad();
        let content = match &self.stage {
            Stage::Loading => return OnAir::Loading { is_playing: !self.is_held_back },
            Stage::Ad | Stage::Video => self.content.as_ref(),
            Stage::Idle | Stage::Upcoming(_) | Stage::Warned(_) | Stage::Failed { .. } => None,
        };
        let Some(content) = content else { return OnAir::Nothing };
        let status = self.status();
        if !is_ad && status.as_ref().is_none_or(|status| status.error.is_some()) {
            return OnAir::Nothing;
        }
        let is_live = if is_ad { content.live.is_some() } else { self.is_live() };
        let length = Some(self.duration()).filter(|&length| length > 0.0 && !is_live && !is_ad);
        OnAir::Video(Airing {
            video_id: &content.player.video_id,
            title: &content.player.title,
            is_ad,
            is_live,
            is_playing: if status.is_some() { self.is_playing() } else { !self.is_held_back },
            is_heard: status.as_ref().is_some_and(|status| status.phase == Phase::Playing),
            position: status.filter(|_| length.is_some()).map_or(0.0, |status| status.position),
            length,
            speed: if is_ad { 1.0 } else { self.rate() },
            can_seek: !is_ad && if is_live { self.can_jump(false) } else { length.is_some() },
            // Only the page knows it.
            has_next: true,
            has_previous: self.has_previous,
        })
    }

    pub fn go_to(&mut self, position: f64, cx: &mut Context<Self>) {
        if !self.is_live() {
            self.seek(position.clamp(0.0, self.duration().max(0.0)), cx);
        }
    }

    // Exactly as far as someone asked for. The player's own keys go further in a fast video.
    pub fn go_by(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(status) = self.status().filter(|_| !self.is_ad() && self.can_jump(seconds > 0.0)) else { return };
        let position = status.position + seconds;
        if self.is_live() { self.seek(position, cx) } else { self.go_to(position, cx) }
    }
}
