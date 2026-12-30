use std::time::Duration;

use ferristube_player::{Phase, Status};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{AD_PROGRESS, BRAND, black, white};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, Context, Div, Pixels, Role, Stateful, Transformation, div, percentage, px, relative, rgb,
};

use super::{Player, Stage};

pub const SHOW: Duration = Duration::from_millis(200);
pub const HIDE: Duration = Duration::from_millis(150);
pub const PLAY: f32 = 56.0;
const BUTTON: f32 = 48.0;
const SPINNER: f32 = 48.0;
const BAR: f32 = 3.0;
const HELD_BAR: f32 = 6.0;
const KNOB: f32 = 12.0;
// Around the bar, for the finger.
const REACH: f32 = 32.0;

impl Player {
    pub(super) fn play_icon(&self, status: Option<&Status>) -> (Icon, &'static str) {
        match status.map(|status| status.phase) {
            Some(Phase::Ended) if matches!(self.stage, Stage::Video) => (Icon::Replay, "Replay"),
            Some(Phase::Playing | Phase::Buffering) => (Icon::Pause, "Pause"),
            None if !self.is_held_back => (Icon::Pause, "Pause"),
            _ => (Icon::Play, "Play"),
        }
    }

    pub(super) fn is_waiting(&self, status: Option<&Status>) -> bool {
        match &self.stage {
            Stage::Failed(_) => false,
            Stage::Loading => true,
            Stage::Ad | Stage::Video => status.is_none_or(|status| status.phase == Phase::Buffering),
        }
    }

    // Over the video across the page. `opacity` is above 0.
    pub(super) fn render_controls(
        &self,
        status: Option<&Status>,
        opacity: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let (icon, label) = self.play_icon(status);
        let has_time = status.is_some() && matches!(self.stage, Stage::Video);
        div()
            .absolute()
            .inset_0()
            .opacity(opacity)
            .bg(black(0.45))
            .child(
                button("shrink", Icon::ExpandMore, "Make it small", 28.0)
                    .absolute()
                    .top_0()
                    .left_0()
                    .on_click(cx.listener(|this, _, _, cx| this.shrink(cx))),
            )
            .when(!self.is_waiting(status), |controls| {
                controls.child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(
                        round("play", icon, label, 32.0)
                            .size(px(PLAY))
                            .bg(black(0.3))
                            // For screen readers. A finger goes to the area around it.
                            .on_click(cx.listener(|this, _, _, cx| this.toggle(cx))),
                    ),
                )
            })
            .when(has_time, |controls| {
                let time = div().absolute().left(px(12.0)).bottom(px(14.0)).flex().gap_1().text_size(px(12.0));
                controls.child(if self.is_live() {
                    time.items_center().child(div().size(px(6.0)).rounded_full().bg(rgb(BRAND))).child("Live")
                } else {
                    time.child(self.times.place.clone())
                        .child(div().text_color(white(0.7)).child("/"))
                        .child(div().text_color(white(0.7)).child(self.times.length.clone()))
                })
            })
    }

    // At the lower edge of the video, thicker while a finger holds it.
    pub(super) fn render_bar(
        &self,
        status: &Status,
        is_up: bool,
        left: Pixels,
        width: Pixels,
        cx: &Context<Self>,
    ) -> Div {
        let is_ad = matches!(self.stage, Stage::Ad);
        let duration = if is_ad { status.duration } else { self.duration() }.max(0.001);
        #[expect(clippy::cast_possible_truncation, reason = "a share needs no more")]
        let share = |time: f64| (time / duration).clamp(0.0, 1.0) as f32;
        let played = if self.is_live() { 1.0 } else { share(self.sought.unwrap_or(status.position)) };
        let buffered = share(status.buffered).max(played);
        let is_held = self.sought.is_some();
        let height = if is_held { HELD_BAR } else { BAR };
        let part = |share: f32| div().absolute().left_0().top_0().h_full().w(relative(share));
        let color = rgb(if is_ad { AD_PROGRESS } else { BRAND });
        div()
            .absolute()
            .left_0()
            .bottom_0()
            .w_full()
            .h(px(if is_ad || !self.place.is_whole() { height } else { REACH }))
            .when(!is_ad && self.place.is_whole(), |bar| bar.occlude().child(self.bar_area(left, width, cx)))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .w_full()
                    .h(px(height))
                    .bg(white(0.25))
                    .child(part(buffered).bg(white(0.35)))
                    .child(part(played).bg(color)),
            )
            .when((is_up || is_held) && !is_ad && !self.is_live(), |bar| {
                bar.child(
                    div()
                        .absolute()
                        .left(relative(played))
                        .ml(px(-KNOB * played))
                        .bottom(px((height - KNOB) / 2.0).max(px(0.0)))
                        .size(px(KNOB))
                        .rounded_full()
                        .bg(color),
                )
            })
    }

    pub(super) fn render_spinner(size: f32) -> impl IntoElement + use<> {
        let turn = Animation::new(Duration::from_millis(1100)).repeat();
        div().absolute().inset_0().flex().items_center().justify_center().child(
            Icon::Spinner.view(size.min(SPINNER), white(1.0)).with_animation("spinner", turn, |icon, time| {
                icon.with_transformation(Transformation::rotate(percentage(time)))
            }),
        )
    }
}

pub fn button(id: &'static str, icon: Icon, label: &'static str, size: f32) -> Stateful<Div> {
    round(id, icon, label, size).occlude()
}

fn round(id: &'static str, icon: Icon, label: &'static str, size: f32) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .active(|button| button.bg(white(0.2)))
        .child(icon.view(size, white(1.0)))
}
