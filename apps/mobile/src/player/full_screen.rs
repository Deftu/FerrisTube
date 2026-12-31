use std::mem::replace;
use std::time::Duration;

use ferristube_phone_sys::{Turn, turn};
use gpui::{Context, Pixels, Size, Task, Window, px};

use super::place::FILL;
use super::{Player, PlayerEvent};
use crate::wide::{Beside, PHONE, is_large};

// A phone turns this fast once it's asked to.
const TURNS: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct FullScreen {
    is_on: bool,
    // By a button or a finger, and not only because the phone is on its side.
    is_wanted: bool,
    // Left by hand while the phone is still on its side.
    was_left: bool,
    was_sideways: Option<bool>,
    turns: Option<Task<()>>,
    // It was asked to turn upright and never did, so it's a low window beside another app.
    stays: bool,
    // Nobody turns a tablet to see a video.
    is_large: bool,
}

// On its side, a phone has no room for more than the video.
fn is_sideways(space: Size<Pixels>) -> bool {
    space.width > space.height && space.height < px(PHONE)
}

impl Player {
    // Whether there's only room for the video, as on a phone on its side. Nothing below it has to be laid out for that.
    pub fn is_alone(&self, window: &Window) -> bool {
        is_sideways(window.viewport_size()) && self.is_whole() && self.place.is_settled()
    }

    // Whether the video's page has two parts.
    pub fn beside(&self, window: &Window) -> Option<Beside> {
        Beside::of(window, self.full.stays)
    }

    pub fn is_full(&self) -> bool {
        self.full.is_on
    }

    // How many times as wide as high an upright or square video is. Turning the phone would only make it smaller.
    pub(super) fn upright_aspect(&self) -> Option<f32> {
        let content = self.content.as_ref()?;
        let format = &content.qualities.shown.format;
        if format.sphere.is_some() {
            return None;
        }
        // Nobody wrote down the size of a download.
        let (width, height) = match (format.width, format.height) {
            (0, _) | (_, 0) => {
                let stats = content.screen.playback.stats();
                (stats.width, stats.height)
            }
            known => known,
        };
        #[expect(clippy::cast_precision_loss, reason = "no video is that large")]
        (width > 0 && height >= width).then_some(width as f32 / height as f32)
    }

    fn is_upright(&self) -> bool {
        self.upright_aspect().is_some()
    }

    // For the next video, which can have another shape.
    pub(super) fn turn_with_video(&self) {
        if self.full.is_on && self.full.was_sideways == Some(false) && !self.is_upright() && !self.full.is_large {
            turn(Turn::Sideways);
        }
    }

    pub fn set_full(&mut self, is_full: bool, cx: &mut Context<Self>) {
        self.full.is_wanted = is_full;
        self.full.was_left = !is_full;
        self.full.turns = None;
        self.controls_until = None;
        match is_full {
            true if self.is_upright() || self.full.is_large => {}
            false if self.full.is_large => turn(Turn::Free),
            // The system shows a still picture of the app while it turns. With the video alone on it, the video seems to
            // turn and grow by itself.
            true if self.full.was_sideways != Some(true) && !cx.reduce_motion() => {
                self.full.turns = Some(cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(FILL).await;
                    turn(Turn::Sideways);
                }));
            }
            true => turn(Turn::Sideways),
            false => {
                turn(Turn::Upright);
                if self.full.was_sideways == Some(true) {
                    self.full.turns = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(TURNS).await;
                        let _ = this.update(cx, |this, cx| {
                            this.full.stays = this.full.was_sideways == Some(true) && !this.full.is_on;
                            cx.notify();
                        });
                    }));
                }
            }
        }
        cx.notify();
    }

    // Belongs in every render, as the phone turns whenever it wants.
    pub(super) fn follow_full(&mut self, window: &Window, cx: &mut Context<Self>) {
        let is_sideways = is_sideways(window.viewport_size());
        // An unfolded phone doesn't stay the way that it was asked to turn.
        if is_large(window) && !replace(&mut self.full.is_large, is_large(window)) {
            turn(Turn::Free);
        }
        self.full.is_large = is_large(window);
        let before = self.full.was_sideways.replace(is_sideways);
        let is_turned = before.is_some_and(|before| before != is_sideways);
        if is_turned {
            self.full.was_left = false;
            self.full.stays = false;
            // Whoever turns the phone back wants to see the page again.
            self.full.is_wanted &= is_sideways || self.is_upright();
        }
        let is_whole = self.is_whole();
        if !is_whole && replace(&mut self.full.is_wanted, false) {
            turn(Turn::Free);
        }
        let is_on = is_whole && (self.full.is_wanted || (is_sideways && !self.full.was_left));
        if self.full.is_on != is_on {
            self.full.is_on = is_on;
            self.stop_zoom();
            self.place.fill(is_on, is_turned, cx);
            cx.emit(PlayerEvent::Moved);
        }
        if window.is_fullscreen() != is_on {
            // The bars of the system come and go with it.
            window.toggle_fullscreen();
        }
    }
}
