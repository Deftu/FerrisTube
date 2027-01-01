use std::time::Duration;

use ferristube_media_sys::Phone;
use ferristube_player::Phase;
use futures::StreamExt;
use gpui::{App, Context, Entity, Subscription, Task};

use super::{Player, Stage};
use crate::listening::{HeadphonesChanged, Why};
use crate::on_air::OnAir;
use crate::settings::{Background, Settings};

// How long the small window can be without anything to draw on before it counts as closed.
const CLOSING: Duration = Duration::from_millis(700);

// Between two looks for a picture that is due.
const SHORTEST_REST: Duration = Duration::from_millis(4);

// Sound while nobody sees the app, and the window above other apps.
pub struct Outside {
    phone: Phone,
    pub is_small: bool,
    // What the phone was told last.
    told: (bool, Option<(u32, u32)>),
    // The person pressed play out there, so it also plays without headphones.
    is_by_hand: bool,
    _headphones: Subscription,
    _closing: Option<Task<()>>,
    _sizes: Task<()>,
    // Hands pictures on while the small window is another one than the app's.
    _pictures: Option<Task<()>>,
}

impl Outside {
    pub fn new(air: &Entity<OnAir>, cx: &mut Context<Player>) -> Self {
        let (phone, mut sizes) = Phone::open();
        let sizes = cx.spawn(async move |this, cx| {
            while let Some(is_small) = sizes.next().await {
                let known = this.update(cx, |this, cx| {
                    this.outside.is_small = is_small;
                    if !is_small {
                        this.rest_unseen(cx);
                    }
                    this.follow_small_window(cx);
                    cx.notify();
                });
                if known.is_err() {
                    return;
                }
            }
        });
        let headphones = cx.subscribe(air, |this, _, _: &HeadphonesChanged, cx| {
            this.outside.is_by_hand = false;
            this.prepare_to_leave(cx);
            this.rest_unseen(cx);
        });
        Self {
            phone,
            is_small: false,
            told: (false, None),
            is_by_hand: false,
            _headphones: headphones,
            _closing: None,
            _sizes: sizes,
            _pictures: None,
        }
    }
}

impl Player {
    // The app's own window gets no frames while nobody sees it, so this goes on by itself.
    fn follow_small_window(&mut self, cx: &Context<Self>) {
        if !Phone::SMALL_WINDOW_IS_APART {
            return;
        }
        self.outside._pictures = self.outside.is_small.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    let rest = this.update(cx, |this, _| {
                        let screen = this.screen()?;
                        if screen.playback.poll() {
                            this.show_in_small_window();
                        }
                        Some(screen.playback.rest())
                    });
                    let Ok(rest) = rest else { return };
                    cx.background_executor().timer(rest.unwrap_or_default().max(SHORTEST_REST)).await;
                }
            })
        });
    }

    pub(super) fn show_in_small_window(&self) {
        if self.outside.phone.wants_picture()
            && let Some(texture) = self.screen().and_then(|screen| screen.playback.shown())
        {
            self.outside.phone.show_picture(&texture);
        }
    }

    // Whether the sound may go on while nobody sees the app. The small window counts as seen.
    pub(super) fn goes_on_unseen(&self, cx: &App) -> bool {
        match cx.global::<Settings>().on_phone.plays_in_background {
            Background::Off => false,
            Background::WithHeadphones => self.outside.is_by_hand || self.air.read(cx).has_headphones(),
            Background::Always => true,
        }
    }

    // Whether the phone lets the sound go on, and shows its notification.
    pub(super) fn is_in_background(&self) -> bool {
        self.outside.told.0
    }

    pub(super) fn play_by_hand(&mut self) {
        self.outside.is_by_hand = !self.is_visible;
    }

    // Whether it may go on although nobody has pressed anything. What somebody paused themselves only does so before their
    // eyes, and what is over or doesn't load stays as it is.
    pub(super) fn may_go_on(&self, why: Why, cx: &App) -> bool {
        let is_waiting = self.status().is_some_and(|status| status.phase == Phase::Paused);
        let is_allowed = self.is_visible || why != Why::Person && self.goes_on_unseen(cx);
        is_waiting && is_allowed && !self.is_broken()
    }

    // Nobody sees the app any more.
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        self.outside.is_by_hand = false;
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
        let is_apart = self.outside.is_small && Phone::SMALL_WINDOW_IS_APART;
        if !self.is_visible && !is_apart && !self.goes_on_unseen(cx) {
            self.air.update(cx, |air, _| air.note(Why::Left));
            self.rest(cx);
        }
    }

    // Only the person can get it going again.
    pub(super) fn is_broken(&self) -> bool {
        matches!(self.stage, Stage::Failed { .. }) || self.status().is_some_and(|status| status.error.is_some())
    }

    // Once by itself, if the stream never came and the request for it had something in it that isn't ours.
    pub(super) fn retry_plainly(&self, cx: &mut Context<Self>) {
        let has_started = self.screen().is_none_or(|screen| screen.playback.stats().shown > 0);
        let video = self.video.as_ref().filter(|_| !has_started && !self.is_saved());
        if video.is_some_and(|video| self.backend.youtube.leave_out_additions(&video.id)) {
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, Self::try_again);
            });
        }
    }

    pub(super) fn try_again(&mut self, cx: &mut Context<Self>) {
        self.start = self.place_to_reload();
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
        let goes_on = match wanted.plays_in_background {
            Background::Off => false,
            // Once it has begun, it stays without them: they may come back, and it couldn't begin again.
            Background::WithHeadphones => {
                let has_begun = !self.is_visible && self.outside.told.0;
                has_begun || wanted.goes_on_with_headphones || self.air.read(cx).has_headphones()
            }
            Background::Always => true,
        };
        let is_open = self.content.is_some() || self.load.is_some();
        let is_playing = self.is_playing();
        let shape = self.screen().filter(|_| wanted.has_small_window && is_playing).map(|screen| {
            let stats = screen.playback.stats();
            (stats.width, stats.height)
        });
        let now = (goes_on && is_open, shape.filter(|(width, height)| *width > 0 && *height > 0));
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
