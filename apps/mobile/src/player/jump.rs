use std::time::Duration;

use ferristube_phone_sys::{Haptic, haptic};
use ferristube_player::Phase;
use ferristube_ui::icons::Icon;
use ferristube_ui::motion::APPEAR;
use ferristube_ui::theme::{black, white};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, Context, FontWeight, Pixels, Point, SharedString, Task, Window, div, px, relative,
};

use super::{Player, Stage};
use crate::letters::Grows;

const SECONDS: u32 = 10;
// Of the video's width, on each side.
const SIDE: f32 = 0.35;
pub const SECOND_TAP: Duration = Duration::from_millis(300);
// More taps add up for this long, and then it goes away.
const STAYS: Duration = Duration::from_millis(700);
// Where the number is, as a share of the width, and how far out the arrow is.
const JUMP_AT: f32 = 0.25;
const TO_ARROW: f32 = 48.0;
const JUMP_PART: f32 = 64.0;
const ARROW: f32 = 30.0;
const DRIFTS: f32 = 12.0;
const DRIFT: Duration = Duration::from_millis(250);
const JUMP_DIM: f32 = 0.2;
const HOLD_TIME: Duration = Duration::from_millis(500);
const HOLD_SPEED: f64 = 2.0;

// What fingers do at the sides of the video, and one that stays where it came down.
#[derive(Default)]
pub struct Jumps {
    // Forgotten once it's too late for a second one.
    tap: Option<(bool, Task<()>)>,
    shown: Option<Jump>,
    hold: Option<Hold>,
}

struct Jump {
    is_forward: bool,
    seconds: u32,
    text: SharedString,
    _end: Task<()>,
}

struct Hold {
    // Whether the video played before. Known once it goes faster.
    was_playing: Option<bool>,
    _wait: Task<()>,
}

impl Player {
    pub(super) fn is_fast(&self) -> bool {
        self.jumps.hold.as_ref().is_some_and(|hold| hold.was_playing.is_some())
    }

    pub(super) fn rate(&self) -> f64 {
        if self.is_fast() { HOLD_SPEED } else { self.speed }
    }

    pub(super) fn start_hold(&mut self, cx: &Context<Self>) {
        let wait = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD_TIME).await;
            let _ = this.update(cx, Self::go_fast);
        });
        self.jumps.hold = Some(Hold { was_playing: None, _wait: wait });
    }

    fn go_fast(&mut self, cx: &mut Context<Self>) {
        let Some(status) = self.status().filter(|status| status.phase != Phase::Ended) else { return };
        if self.is_live() {
            return;
        }
        let (Stage::Video, Some(hold), Some(content)) = (&self.stage, &mut self.jumps.hold, &self.content) else {
            return;
        };
        hold.was_playing = Some(status.phase != Phase::Paused);
        content.screen.playback.set_speed(HOLD_SPEED);
        content.screen.playback.play();
        self.controls_until = None;
        haptic(Haptic::LongPress);
        self.tell_again(cx);
        self.wake(cx);
    }

    // Returns true if it went faster, and the finger is used up.
    pub(super) fn end_hold(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(was_playing) = self.jumps.hold.take().and_then(|hold| hold.was_playing) else { return false };
        if let Some(content) = &self.content {
            content.screen.playback.set_speed(self.speed);
            if !was_playing {
                content.screen.playback.pause();
            }
        }
        self.tell_again(cx);
        self.wake(cx);
        true
    }

    // Returns true if it was the second tap at this side, or one more.
    pub(super) fn tap_side(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) -> bool {
        let last = self.jumps.tap.take();
        if !matches!(self.stage, Stage::Video) || !self.can_seek() || self.screen().is_none() {
            return false;
        }
        let picture = self.place.whole(self.space(window));
        let share = (at.x - picture.left()) / picture.size.width.max(px(1.0));
        let is_forward = share > 0.5;
        if (SIDE..1.0 - SIDE).contains(&share) || !self.can_jump(is_forward) {
            return false;
        }
        let goes_on = self.jumps.shown.as_ref().is_some_and(|jump| jump.is_forward == is_forward);
        let is_second = last.is_some_and(|(side, _)| side == is_forward);
        if !goes_on && !is_second {
            let forget = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SECOND_TAP).await;
                let _ = this.update(cx, |this, cx| {
                    this.jumps.tap = None;
                    cx.notify();
                });
            });
            self.jumps.tap = Some((is_forward, forget));
            return false;
        }
        self.jump(is_forward, cx);
        true
    }

    pub(super) fn jump(&mut self, is_forward: bool, cx: &mut Context<Self>) {
        let position = self.status().map_or(0.0, |status| status.position);
        let way = f64::from(SECONDS);
        self.seek(position + if is_forward { way } else { -way }, cx);
        let before = self.jumps.shown.take().filter(|jump| jump.is_forward == is_forward);
        let seconds = before.map_or(0, |jump| jump.seconds) + SECONDS;
        let end = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |this, cx| {
                this.jumps.shown = None;
                cx.notify();
            });
        });
        self.jumps.shown = Some(Jump {
            is_forward,
            seconds,
            text: format!("{}{seconds}", if is_forward { '+' } else { '-' }).into(),
            _end: end,
        });
        // The first tap brought them up.
        self.controls_until = None;
    }

    // The first tap brings buttons to where the second one lands.
    pub(super) fn may_jump(&self) -> bool {
        self.jumps.tap.is_some()
    }

    pub(super) fn is_jumping(&self) -> bool {
        self.jumps.shown.is_some()
    }

    // The number, and an arrow further out that drifts away with each tap.
    pub(super) fn render_jump(&self) -> Option<impl IntoElement + use<>> {
        let jump = self.jumps.shown.as_ref()?;
        let middle = if jump.is_forward { 1.0 - JUMP_AT } else { JUMP_AT };
        let out = if jump.is_forward { 1.0 } else { -1.0 };
        let icon = if jump.is_forward { Icon::Forward } else { Icon::Back };
        let part = move |way: f32| {
            let place = div().absolute().top_0().h_full().left(relative(middle)).ml(px(way - JUMP_PART / 2.0));
            place.w(px(JUMP_PART)).flex().items_center().justify_center()
        };
        let drift = Animation::new(DRIFT).with_easing(|time| APPEAR.at(time));
        let arrow = part(out * TO_ARROW).child(icon.view(ARROW, white(1.0)));
        let arrow = arrow.with_animation(("jump", jump.seconds), drift, move |arrow, time| {
            arrow.ml(px(out * (TO_ARROW - DRIFTS * (1.0 - time)) - JUMP_PART / 2.0)).opacity(0.3 + 0.7 * time)
        });
        let number = part(0.0).text_size(px(17.0)).font_weight(FontWeight::BOLD).child(jump.text.clone());
        Some(div().absolute().inset_0().bg(black(JUMP_DIM)).child(arrow).child(number))
    }

    pub fn render_hold() -> impl IntoElement {
        div().absolute().top(px(12.0)).left_0().right_0().flex().justify_center().child(
            div()
                .tall(32.0)
                .px_4()
                .flex()
                .items_center()
                .gap_1()
                .rounded_full()
                .bg(black(0.6))
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .child("2x")
                .child(Icon::FastForward.view(20.0, white(1.0))),
        )
    }
}
