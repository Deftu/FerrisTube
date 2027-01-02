use std::time::Duration;

use ferristube_media_sys::{Buttons, Media, Press};
use ferristube_text as text;
use gpui::{Context, Entity};

use super::short::Short;
use super::{ShortChanged, ShortsPage};
use crate::on_air::{OnAir, Pressed, Source, Told};

impl ShortsPage {
    pub(super) fn tell_system(&mut self, cx: &mut Context<Self>) {
        cx.emit(ShortChanged);
        let (Some(short), Some(order)) = (self.current().cloned().filter(|_| self.is_shown), &self.order) else {
            return;
        };
        let (has_next, has_previous) =
            (order.short_after(self.at).is_some() || order.next().is_some(), order.short_before(self.at).is_some());
        let short = short.read(cx);
        let Some(clip) = &short.clip else { return };
        let is_playing = short.is_playing();
        let now = Told { id: short.id.clone(), is_playing, is_ad: false, has_next, has_previous };
        // This comes with every step of the progress bar.
        if self.air.read(cx).knows(Source::Short, &now) {
            return;
        }
        let about = short.about.as_ref();
        let title = Some(clip.title()).filter(|title| !title.is_empty());
        let title = title.or_else(|| Some(about?.texts.plain_title.as_ref())).unwrap_or(text::shorts::UNNAMED.get());
        let length = Some(clip.duration()).filter(|length| *length > 0.0);
        let media = Media {
            title: title.to_owned(),
            channel: about.map(|about| about.channel_name.to_string()),
            is_live: false,
            is_playing,
            position: Duration::from_secs_f64(short.position().max(0.0)),
            length: length.map(Duration::from_secs_f64),
            speed: short.speed(),
            buttons: Buttons { has_next, has_previous, can_seek: length.is_some() },
        };
        self.air.update(cx, |air, cx| {
            air.stay_awake(Source::Short, is_playing, cx);
            air.tell(Source::Short, now, || media, cx);
        });
    }

    pub(super) fn on_pressed(&mut self, _: Entity<OnAir>, pressed: &Pressed, cx: &mut Context<Self>) {
        let Some(short) = self.current().filter(|_| self.is_shown && pressed.on == Source::Short).cloned() else {
            return;
        };
        let is_playing = short.read(cx).is_playing();
        // The sound stays with the app, which the person has to open first.
        if !self.is_visible && !matches!(pressed.press, Press::Pause | Press::Stop) && !is_playing {
            return;
        }
        match pressed.press {
            Press::Next => return self.step(1, 0.0, cx),
            Press::Previous => return self.step(-1, 0.0, cx),
            Press::Stop => {
                self.pause(cx);
                return self.air.update(cx, |air, cx| air.clear(Source::Short, cx));
            }
            _ => {}
        }
        short.update(cx, |short: &mut Short, cx| match pressed.press {
            Press::Play => short.set_playing(true, cx),
            Press::Pause => short.set_playing(false, cx),
            Press::Toggle => short.set_playing(!is_playing, cx),
            Press::SeekBy(way) => short.seek(short.position() + way, cx),
            Press::SeekTo(position) => short.seek(position, cx),
            Press::Next | Press::Previous | Press::Stop => {}
        });
    }
}
