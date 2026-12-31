use std::time::Duration;

use ferristube_media_sys::Phone;
use futures::StreamExt;
use gpui::{Context, Task};

use super::{Player, Stage};
use crate::settings::Settings;

// How long the small window can be without anything to draw on before it counts as closed.
const CLOSING: Duration = Duration::from_millis(700);

// Sound while nobody sees the app, and the window above other apps.
pub struct Outside {
    phone: Phone,
    pub is_small: bool,
    // What the phone was told last.
    told: (bool, Option<(u32, u32)>),
    _closing: Option<Task<()>>,
    _sizes: Task<()>,
}

impl Outside {
    pub fn new(cx: &Context<Player>) -> Self {
        let (phone, mut sizes) = Phone::open();
        let sizes = cx.spawn(async move |this, cx| {
            while let Some(is_small) = sizes.next().await {
                let known = this.update(cx, |this, cx| {
                    this.outside.is_small = is_small;
                    if !is_small {
                        this.rest_unseen(cx);
                    }
                    cx.notify();
                });
                if known.is_err() {
                    return;
                }
            }
        });
        Self { phone, is_small: false, told: (false, None), _closing: None, _sizes: sizes }
    }
}

impl Player {
    // Whether the sound may go on while nobody sees the app. The small window counts as seen.
    pub(super) fn goes_on_unseen(cx: &Context<Self>) -> bool {
        cx.global::<Settings>().on_phone.plays_in_background
    }

    // Nobody sees the app any more.
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        if !self.outside.is_small {
            return self.rest_unseen(cx);
        }
        // Android says only afterwards that the person has closed the small window, and nothing at all if the phone was
        // locked. It can also take away what there is to draw on for a moment.
        self.outside._closing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSING).await;
            let _ = this.update(cx, Self::rest_unseen);
        }));
    }

    fn rest_unseen(&mut self, cx: &mut Context<Self>) {
        if !self.is_visible && !Self::goes_on_unseen(cx) {
            self.rest(cx);
        }
    }

    // Only the person can get it going again.
    pub(super) fn is_broken(&self) -> bool {
        matches!(self.stage, Stage::Failed { .. }) || self.status().is_some_and(|status| status.error.is_some())
    }

    pub(super) fn try_again(&mut self, cx: &mut Context<Self>) {
        self.start = self.status().map_or(self.start, |status| status.position);
        self.load(cx);
    }

    pub(super) fn follow_settings(&mut self, cx: &mut Context<Self>) {
        self.follow_channel_speed(cx);
        self.follow_allowed(cx);
        self.prepare_to_leave(cx);
    }

    // Android has to know before the person leaves the app. From then on, it doesn't let the sound's service start any
    // more, so that one stays from the first moment on, also through pauses and while the next video loads.
    pub(super) fn prepare_to_leave(&mut self, cx: &Context<Self>) {
        let wanted = &cx.global::<Settings>().on_phone;
        let is_open = self.content.is_some() || self.load.is_some();
        let is_playing = self.is_playing();
        let shape = self.screen().filter(|_| wanted.has_small_window && is_playing).map(|screen| {
            let stats = screen.playback.stats();
            (stats.width, stats.height)
        });
        let now = (wanted.plays_in_background && is_open, shape.filter(|(width, height)| *width > 0 && *height > 0));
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
