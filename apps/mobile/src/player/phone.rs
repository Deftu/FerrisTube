use ferristube_media_sys::Phone;
use futures::StreamExt;
use gpui::{Context, Task};

use super::Player;
use crate::settings::Settings;

// Sound while nobody sees the app, and the window above other apps.
pub struct Outside {
    phone: Phone,
    pub is_small: bool,
    // What the phone was told last.
    told: (bool, Option<(u32, u32)>),
    _sizes: Task<()>,
}

impl Outside {
    pub fn new(cx: &Context<Player>) -> Self {
        let (phone, mut sizes) = Phone::open();
        let sizes = cx.spawn(async move |this, cx| {
            while let Some(is_small) = sizes.next().await {
                let known = this.update(cx, |this, cx| {
                    this.outside.is_small = is_small;
                    cx.notify();
                });
                if known.is_err() {
                    return;
                }
            }
        });
        Self { phone, is_small: false, told: (false, None), _sizes: sizes }
    }
}

impl Player {
    pub(super) fn goes_on_outside(&self, cx: &Context<Self>) -> bool {
        self.outside.is_small || cx.global::<Settings>().on_phone.plays_in_background
    }

    // Android has to know before the person leaves the app.
    pub(super) fn prepare_to_leave(&mut self, cx: &Context<Self>) {
        let wanted = &cx.global::<Settings>().on_phone;
        let is_playing = self.is_playing();
        let shape = self.screen().filter(|_| wanted.has_small_window && is_playing).map(|screen| {
            let stats = screen.playback.stats();
            (stats.width, stats.height)
        });
        let now = (wanted.plays_in_background && is_playing, shape.filter(|(width, height)| *width > 0 && *height > 0));
        if self.outside.told == now {
            return;
        }
        self.outside.told = now;
        let phone = &self.outside.phone;
        if let Err(error) = phone.set_in_background(now.0).and_then(|()| phone.set_small_window(now.1)) {
            log::warn!("the phone wasn't told how the video goes on: {error:#}");
        }
    }
}
