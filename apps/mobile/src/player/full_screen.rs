use std::mem::replace;

use ferristube_phone_sys::{Turn, turn};
use gpui::{Context, Task, Window, px};

use super::place::FILL;
use super::{Player, PlayerEvent};

// A screen whose shorter side has less than this is a phone's. On its side, it has no room for more than the video.
const PHONE: f32 = 600.0;

#[derive(Default)]
pub struct FullScreen {
    is_on: bool,
    // By a button or a finger, and not only because the phone is on its side.
    is_wanted: bool,
    // Left by hand while the phone is still on its side.
    was_left: bool,
    was_sideways: Option<bool>,
    turns: Option<Task<()>>,
}

impl Player {
    pub fn is_full(&self) -> bool {
        self.full.is_on
    }

    // Taller than wide, so that turning the phone would only make it smaller.
    fn is_upright(&self) -> bool {
        let format = self.content.as_ref().map(|content| &content.qualities.shown.format);
        format.is_some_and(|format| format.height > format.width)
    }

    pub fn set_full(&mut self, is_full: bool, cx: &mut Context<Self>) {
        self.full.is_wanted = is_full;
        self.full.was_left = !is_full;
        self.full.turns = None;
        self.controls_until = None;
        match is_full {
            true if self.is_upright() => {}
            // The system shows a still picture of the app while it turns. With the video alone on it, the video seems to
            // turn and grow by itself.
            true if self.full.was_sideways != Some(true) && !cx.reduce_motion() => {
                self.full.turns = Some(cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(FILL).await;
                    turn(Turn::Sideways);
                }));
            }
            true => turn(Turn::Sideways),
            false => turn(Turn::Upright),
        }
        cx.notify();
    }

    // Belongs in every render, as the phone turns whenever it wants.
    pub(super) fn follow_full(&mut self, window: &Window, cx: &mut Context<Self>) {
        let space = window.viewport_size();
        let is_sideways = space.width > space.height && space.height < px(PHONE);
        let before = self.full.was_sideways.replace(is_sideways);
        let is_turned = before.is_some_and(|before| before != is_sideways);
        if is_turned {
            self.full.was_left = false;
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
