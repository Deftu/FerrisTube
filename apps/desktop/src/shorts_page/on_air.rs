use ferristube_player::Phase;
use gpui::{App, SharedString};

use super::short_view::Stage;
use super::{First, ShortsPage};
use crate::media_controls::{Airing, Cover, OnAir, Words};
use crate::streamer::{TITLE_HIDDEN, channel_label, without_handles};

impl ShortsPage {
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    // For the system's media controls.
    pub fn on_air<'a>(&'a self, cx: &'a App) -> OnAir<'a> {
        let (Some(short), Some(order)) = (self.current(), &self.order) else {
            return if matches!(self.first, First::Failed) {
                OnAir::Nothing
            } else {
                OnAir::Loading { is_playing: true }
            };
        };
        let short = short.read(cx);
        let is_playing = short.is_playing();
        let Some(clip) = &short.clip else {
            let is_stuck = matches!(short.stage, Stage::Warned(_) | Stage::Failed { .. });
            return if is_stuck { OnAir::Nothing } else { OnAir::Loading { is_playing } };
        };
        let status = clip.playback().status();
        if status.error.is_some() {
            return OnAir::Nothing;
        }
        let length = Some(clip.duration()).filter(|&length| length > 0.0);
        OnAir::Video(Airing {
            video_id: &short.link.video_id,
            title: clip.title(),
            is_ad: false,
            is_live: false,
            is_playing,
            is_heard: status.phase == Phase::Playing,
            position: status.position,
            length,
            speed: self.player.read(cx).speed(),
            can_seek: length.is_some(),
            has_next: order.short_after(self.at).is_some() || order.next().is_some(),
            has_previous: order.short_before(self.at).is_some(),
        })
    }

    // What others may read of the current one, like on the page. `title` is what there is until its details have loaded.
    pub fn words(&self, title: &SharedString, cx: &App) -> Words {
        let short = self.current().map(|short| short.read(cx));
        if short.is_some_and(|short| short.is_title_covered(cx)) {
            return Words { title: TITLE_HIDDEN.into(), channel: None, cover: None };
        }
        let about = short.and_then(|short| short.about.as_ref());
        Words {
            title: without_handles(about.map_or(title, |about| &about.texts.plain_title), cx),
            channel: about.map(|about| channel_label(&about.channel_name, Some(&about.channel_id), cx)),
            cover: Cover::of(false, cx),
        }
    }
}
