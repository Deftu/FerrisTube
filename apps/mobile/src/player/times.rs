use ferristube_text as text;
use ferristube_ui::clock;
use gpui::SharedString;

use super::Player;

// The words that change while a video plays, made once a second and not for each frame.
#[derive(Default)]
pub struct Times {
    pub place: SharedString,
    pub length: SharedString,
    pub chapter: Option<SharedString>,
    pub ad: SharedString,
    pub skip: SharedString,
    pub visit: SharedString,
}

impl Player {
    pub(super) fn tell_time(&mut self) {
        let Some(status) = self.status() else { return };
        if let Some(running) = &self.ads.current {
            let left = clock((status.duration - status.position).max(0.0).ceil());
            self.times.ad = match self.ads.count {
                0 | 1 => text::player::ad_left(&left),
                count => text::player::ad_left_of(text::player::AdLeftOfValues {
                    number: &self.ads.number.to_string(),
                    total: &count.to_string(),
                    time: &left,
                }),
            }
            .into();
            let until_skip = running.seconds_until_skip(status.position).unwrap_or(0.0).ceil();
            self.times.skip = text::player::ad_skip_in(&until_skip.to_string()).into();
            self.times.visit =
                running.ad.button.clone().map_or_else(|| text::player::AD_VISIT.get().into(), Into::into);
            return;
        }
        let length = clock(self.duration());
        if self.times.length != length {
            self.times.length = length.into();
        }
        let position = self.sought.unwrap_or(status.position);
        self.times.place = if self.is_live() { self.time_behind(position) } else { clock(position).into() };
        self.times.chapter = self.chapters.title_at(position);
    }
}
