use std::time::Duration;

use ferristube_player::{Phase, Status};
use ferristube_tidy::Part;
use ferristube_ui::captions::Captioned;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{AD_PROGRESS, BRAND, black, white};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, ClickEvent, Context, Div, Edges, Pixels, Role, Stateful, Toggled, Transformation,
    Window, div, percentage, px, relative, rgb,
};

use super::{Player, Stage};
use crate::settings::Settings;
use crate::tools::hides;
use crate::watch::Watch;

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
// The row above the bar begins this far from the lower edge.
const LOW_ROW: f32 = 20.0;
const BESIDE_PLAY: f32 = 36.0;
// Of something that is there but does nothing now.
const OFF: f32 = 0.4;
const SWITCH_WIDTH: f32 = 36.0;
const SWITCH: f32 = 20.0;
const SWITCH_KNOB: f32 = 16.0;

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
            Stage::Failed { .. } => false,
            Stage::Loading => true,
            Stage::Ad | Stage::Video => status.is_none_or(|status| status.phase == Phase::Buffering),
        }
    }

    // Over the video across the page. `opacity` is above 0. The picture can be larger than what is free of the system's
    // bars and the camera, which `room` is.
    pub(super) fn render_controls(
        &self,
        status: Option<&Status>,
        opacity: f32,
        room: Edges<Pixels>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let (icon, label) = self.play_icon(status);
        let is_full = self.is_full();
        let has_video = status.is_some() && matches!(self.stage, Stage::Video);
        let shrink =
            button("shrink", Icon::ExpandMore, if is_full { "Leave full screen" } else { "Make it small" }, 28.0)
                .on_click(cx.listener(
                    |this, _, _, cx| if this.is_full() { this.set_full(false, cx) } else { this.shrink(cx) },
                ));
        let play = (!self.is_waiting(status)).then(|| {
            round("play", icon, label, 32.0)
                .size(px(PLAY))
                .bg(black(0.3))
                // For screen readers. A finger goes to the area around it.
                .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)))
        });
        let middle = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(BESIDE_PLAY))
            .child(step(
                "previous",
                Icon::Previous,
                "Previous video",
                self.has_previous(cx),
                cx.listener(|this, _, _, cx| {
                    this.go_back(cx);
                }),
            ))
            .child(div().size(px(PLAY)).children(play))
            .child(step(
                "next",
                Icon::Next,
                "Next video",
                self.has_next(cx),
                cx.listener(|this, _, _, cx| {
                    this.play_next(cx);
                }),
            ));
        div()
            .absolute()
            .inset_0()
            .opacity(opacity)
            .bg(black(0.45))
            .child(middle)
            .child(
                div()
                    .absolute()
                    .top(room.top)
                    .left(room.left)
                    .right(room.right)
                    .flex()
                    .items_center()
                    .child(shrink)
                    .child(div().flex_1())
                    .when(has_video, |top| {
                        top.when(!hides(Part::AutoplaySwitch, cx), |top| top.child(self.render_autoplay(cx)))
                            .when(self.has_captions(), |top| {
                                let is_on = self.captions.is_on;
                                let captions =
                                    button("captions", Icon::Captions, "Captions", 24.0).aria_selected(is_on);
                                top.child(captions.when(!is_on, |button| button.opacity(OFF)).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.toggle_captions(cx);
                                        this.show_controls(cx);
                                    },
                                )))
                            })
                            .child(
                                button("settings", Icon::SettingsOutline, "Settings", 24.0)
                                    .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx))),
                            )
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(room.left)
                    .right(room.right)
                    .bottom(room.bottom + px(LOW_ROW))
                    .h(px(BUTTON))
                    .pl(px(12.0))
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(12.0))
                    .when(has_video, |low| self.fill_low_row(low, cx))
                    .child(div().flex_1())
                    .child(if is_full {
                        button("full-screen", Icon::FullscreenExit, "Leave full screen", 24.0)
                            .on_click(cx.listener(|this, _, _, cx| this.set_full(false, cx)))
                    } else {
                        button("full-screen", Icon::Fullscreen, "Full screen", 24.0)
                            .on_click(cx.listener(|this, _, _, cx| this.set_full(true, cx)))
                    }),
            )
    }

    fn fill_low_row(&self, low: Div, cx: &Context<Self>) -> Div {
        if self.is_live() {
            return low.child(div().size(px(6.0)).rounded_full().bg(rgb(BRAND))).child("Live");
        }
        low.child(self.times.place.clone())
            .child(div().text_color(white(0.7)).child("/"))
            .child(div().text_color(white(0.7)).child(self.times.length.clone()))
            .children(self.times.chapter.clone().filter(|_| !self.has_prompt()).map(|title| {
                div()
                    .id("chapter")
                    .role(Role::Button)
                    .aria_label("Chapters")
                    .occlude()
                    .min_w_0()
                    .h_full()
                    .px_1()
                    .flex()
                    .items_center()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_full_off(cx);
                        this.watch.update(cx, Watch::show_chapters);
                    }))
                    .child(div().flex_none().pr_1().child("·"))
                    .child(div().min_w_0().truncate().child(title))
                    .child(Icon::Forward.view(16.0, white(1.0)))
            }))
    }

    // The chapters are on the page, which has no room in full screen.
    fn set_full_off(&mut self, cx: &mut Context<Self>) {
        if self.is_full() {
            self.set_full(false, cx);
        }
        self.controls_until = None;
    }

    fn render_autoplay(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let is_on = cx.global::<Settings>().autoplay;
        let knob = div()
            .absolute()
            .top(px((SWITCH - SWITCH_KNOB) / 2.0))
            .size(px(SWITCH_KNOB))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(white(1.0))
            .child(if is_on { Icon::Play } else { Icon::Pause }.view(12.0, black(1.0)));
        let knob = if is_on { knob.right(px(2.0)) } else { knob.left(px(2.0)) };
        div()
            .id("autoplay")
            .role(Role::Switch)
            .aria_label("Autoplay")
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .occlude()
            .h(px(BUTTON))
            .px(px(10.0))
            .flex()
            .items_center()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_autoplay(cx)))
            .child(
                div()
                    .relative()
                    .w(px(SWITCH_WIDTH))
                    .h(px(SWITCH))
                    .rounded_full()
                    .bg(white(if is_on { 0.5 } else { 0.25 }))
                    .child(knob),
            )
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
                    .child(part(played).bg(color))
                    .when(!is_ad, |bar| bar.children(self.render_marks())),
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

    pub fn render_spinner(size: f32) -> impl IntoElement + use<> {
        let turn = Animation::new(Duration::from_millis(1100)).repeat();
        div().absolute().inset_0().flex().items_center().justify_center().child(
            Icon::Spinner.view(size.min(SPINNER), white(1.0)).with_animation("spinner", turn, |icon, time| {
                icon.with_transformation(Transformation::rotate(percentage(time)))
            }),
        )
    }
}

// To another video. Where there's none, it keeps its place but takes no fingers.
fn step(
    id: &'static str,
    icon: Icon,
    label: &'static str,
    is_there: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    if is_there { button(id, icon, label, 32.0).on_click(on_click) } else { round(id, icon, label, 32.0).opacity(OFF) }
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
