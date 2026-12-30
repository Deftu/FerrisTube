use std::time::{Duration, Instant};

use ferristube_player::Phase;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, KeyUpEvent, Pixels, Point, Task, Window, div, px};

use super::view::{PlayerView, Stage};
use crate::icons::Icon;
use crate::theme::{black, white};

const HOLD_TIME: Duration = Duration::from_millis(500);
const HOLD_SPEED: f64 = 2.0;
const SLACK: f64 = 10.0;

// Holding the mouse button or a key plays at double speed until it's released.
pub struct Hold {
    trigger: Trigger,
    // Known once the video plays faster.
    was_playing: Option<bool>,
    _wait: Task<()>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trigger {
    Mouse(Point<Pixels>),
    // Whether a short press starts or pauses the video.
    Key { key: String, toggles: bool },
}

impl Hold {
    pub fn is_fast(&self) -> bool {
        self.was_playing.is_some()
    }
}

impl PlayerView {
    pub(super) fn is_fast(&self) -> bool {
        self.hold.as_ref().is_some_and(Hold::is_fast)
    }

    pub(super) fn rate(&self) -> f64 {
        if self.is_fast() { HOLD_SPEED } else { self.speed }
    }

    pub(super) fn start_hold(&mut self, trigger: Trigger, cx: &Context<Self>) {
        let wait = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD_TIME).await;
            let _ = this.update(cx, Self::go_fast);
        });
        self.hold = Some(Hold { trigger, was_playing: None, _wait: wait });
    }

    fn go_fast(&mut self, cx: &mut Context<Self>) {
        let Some(status) = self.status().filter(|status| status.phase != Phase::Ended) else { return };
        let (Stage::Video, Some(hold), Some(content)) = (&self.stage, &mut self.hold, &self.content) else { return };
        hold.was_playing = Some(status.phase != Phase::Paused);
        content.screen.playback.set_speed(HOLD_SPEED);
        content.screen.playback.play();
        self.visible_until = Instant::now();
        self.wake(cx);
    }

    // Returns true when it has played faster, and the click or key press is used up.
    pub(super) fn end_hold(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(was_playing) = self.hold.take().and_then(|hold| hold.was_playing) else { return false };
        if let Some(content) = &self.content {
            content.screen.playback.set_speed(self.speed);
            if !was_playing {
                content.screen.playback.pause();
            }
        }
        self.wake(cx);
        true
    }

    pub(super) fn cancel_hold_after(&mut self, position: Point<Pixels>) {
        self.hold.take_if(|hold| match hold.trigger {
            Trigger::Mouse(start) => !hold.is_fast() && (position - start).magnitude() >= SLACK,
            Trigger::Key { .. } => false,
        });
    }

    pub fn on_key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.release_view_key(&event.keystroke.key) {
            return;
        }
        let Some(Trigger::Key { key, toggles }) = self.hold.as_ref().map(|hold| &hold.trigger) else { return };
        let (is_released, toggles) = (event.keystroke.key == *key, *toggles);
        if is_released && !self.end_hold(cx) && toggles {
            self.toggle_playing_with_icon(cx);
        }
    }

    pub(super) fn render_hold() -> Div {
        div().absolute().top(px(20.0)).left_0().right_0().flex().justify_center().child(
            div()
                .h(px(32.0))
                .px_4()
                .flex()
                .items_center()
                .gap_1()
                .rounded_full()
                .bg(black(0.6))
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .child("2x")
                .child(Icon::FastForward.view(24.0, white(1.0))),
        )
    }
}
