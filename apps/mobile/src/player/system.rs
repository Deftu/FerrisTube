use std::time::Duration;

use ferristube_media_sys::{Buttons, Media, Press};
use gpui::{Context, Entity};

use super::{Player, Stage};
use crate::on_air::{OnAir, Pressed, Source, Told};

impl Player {
    pub(super) fn tell_system(&mut self, cx: &mut Context<Self>) {
        let is_playing = self.is_playing() && !self.is_broken();
        self.air.update(cx, |air, cx| air.stay_awake(Source::Video, is_playing, cx));
        // Told of a pause here, Android would let a locked phone sleep before the next video has loaded, and other apps
        // would begin to play.
        if self.is_going_on {
            return;
        }
        let is_ad = matches!(self.stage, Stage::Ad);
        let (has_next, has_previous) = (self.has_next(cx), self.has_previous(cx));
        // While the next video loads, the phone keeps the last one. It would let the app sleep otherwise.
        // One that hasn't begun may take hours, so the phone hears of that.
        let has_none = self.is_broken() || matches!(self.stage, Stage::Upcoming(_));
        let Some(position) = self.status().map(|status| status.position).or(has_none.then_some(self.start)) else {
            return;
        };
        let Some(video) = &self.video else { return };
        let now = Told { id: video.id.clone(), is_playing, is_ad, has_next, has_previous };
        let media = || {
            let is_live = self.is_live();
            let length = Some(self.duration()).filter(|length| *length > 0.0 && !is_live);
            let title = self.content.as_ref().map(|content| content.found.title.clone());
            Media {
                title: title.filter(|title| !title.is_empty()).unwrap_or_else(|| video.title.to_string()),
                channel: video.channel.as_ref().map(ToString::to_string),
                is_live,
                is_playing,
                position: Duration::from_secs_f64(position.max(0.0)),
                length: length.map(Duration::from_secs_f64),
                speed: if is_ad { 1.0 } else { self.rate() },
                buttons: Buttons { has_next, has_previous, can_seek: !is_ad && !is_live && self.content.is_some() },
            }
        };
        self.air.update(cx, |air, cx| air.tell(Source::Video, now, media, cx));
    }

    // Before the phone hears of a jump, it counts on from where it was.
    pub(super) fn tell_again(&self, cx: &mut Context<Self>) {
        self.air.update(cx, |air, _| air.forget());
    }

    pub(super) fn on_pressed(&mut self, _: Entity<OnAir>, pressed: &Pressed, cx: &mut Context<Self>) {
        if pressed.on == Source::Video {
            self.on_press(pressed.press, cx);
        }
    }

    fn on_press(&mut self, press: Press, cx: &mut Context<Self>) {
        // The sound stays with the app, which the person has to open first.
        let can_start = self.is_visible || Self::goes_on_unseen(cx) || self.is_playing();
        if !can_start && !matches!(press, Press::Pause | Press::Stop) {
            return;
        }
        if !matches!(press, Press::Stop) {
            self.leave_precise(cx);
        }
        match press {
            Press::Play | Press::Toggle if self.is_broken() => self.try_again(cx),
            Press::Play => self.set_playing(true, cx),
            Press::Pause => self.set_playing(false, cx),
            Press::Toggle => self.set_playing(!self.is_playing(), cx),
            Press::SeekBy(way) => {
                let position = self.status().map_or(0.0, |status| status.position);
                self.seek(position + way, cx);
            }
            Press::SeekTo(position) => self.seek(position, cx),
            Press::Stop => self.close(cx),
            Press::Next => self.play_next(cx),
            Press::Previous => self.go_back(cx),
        }
    }
}
