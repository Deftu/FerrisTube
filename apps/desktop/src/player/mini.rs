use ferristube_player::{Phase, Status};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Stateful, Window, div, px};

use super::controls::clock;
use super::layout::Layout;
use super::pip::PipState;
use super::view::{PlayerEvent, PlayerView, Shape, Stage};
use super::volume::VolumePanel;
use crate::icons::Icon;
use crate::key_hint::KeyHint;
use crate::shortcuts::Shortcut;
use crate::theme::white;

const PLAY: f32 = 42.0;
const NEIGHBOUR: f32 = 32.0;
const CORNER: f32 = 40.0;
const ROW: f32 = 264.0;
// Of the player's width, for one that has no room for the whole row.
const ROW_SHARE: f32 = 0.66;
const ROUNDING: f32 = 12.0;
// Puts the middle of the progress bar's mouse area close to the lower edge.
const PROGRESS_BOTTOM: f32 = -2.0;

impl PlayerView {
    pub fn set_shape(&mut self, shape: Shape, cx: &mut Context<Self>) {
        if self.shape == shape {
            return;
        }
        self.close_fine(cx);
        self.shape = shape;
        self.pip = PipState::new(self.picture_ratio());
        self.forget_frame();
        self.end_hold(cx);
        self.let_go_of_view();
        self.menu = None;
        self.close_context_menu(cx);
        self.volume_panel = VolumePanel::default();
        // It has moved away from the mouse.
        self.is_hovered = false;
        self.wake(cx);
    }

    pub fn can_go_on(&self) -> bool {
        match self.stage {
            Stage::Loading | Stage::Ad => true,
            Stage::Video => {
                self.breaks.is_holding_end() || self.status().is_some_and(|status| status.phase != Phase::Ended)
            }
            Stage::Idle | Stage::Upcoming(_) | Stage::Warned(_) | Stage::Failed { .. } => false,
        }
    }

    pub fn has_ended(&self) -> bool {
        !self.is_ad() && self.status().is_some_and(|status| status.phase == Phase::Ended)
    }

    // Once it has loaded.
    pub fn length(&self) -> Option<SharedString> {
        let duration = if self.is_live() { 0.0 } else { self.duration() };
        (duration > 0.0).then(|| clock(duration).into())
    }

    pub(super) fn are_mini_controls_visible(&self) -> bool {
        let is_used = if self.is_pip() { self.are_pip_controls_visible() } else { self.is_hovered };
        is_used
            || self.progress.is_dragged()
            || (self.has_ended() && !self.is_playing())
            || matches!(self.stage, Stage::Failed { .. })
    }

    pub(super) fn render_mini(
        &self,
        status: Option<&Status>,
        layout: &Layout,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let (opacity, is_pip) = (self.controls.value(), self.is_pip());
        let expand_label: KeyHint =
            if is_pip { "Back to FerrisTube".into() } else { ("Expand", Shortcut::Miniplayer).into() };
        div()
            .absolute()
            .inset_0()
            .when(opacity > 0.0, |mini| {
                mini.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(opacity)
                        .children(status.map(|status| self.render_mini_controls(status, layout, cx)))
                        .child(
                            button("expand", Icon::Expand, expand_label, CORNER, 24.0)
                                .when(is_pip, InteractiveElement::occlude)
                                .absolute()
                                .top_0()
                                .left_0()
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(PlayerEvent::Expand);
                                })),
                        )
                        .when(!is_pip, |mini| {
                            mini.child(
                                button("pip", Icon::PictureInPicture, "Picture in picture", CORNER, 24.0)
                                    .absolute()
                                    .top_0()
                                    .left(px(CORNER))
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.stop_propagation();
                                        cx.emit(PlayerEvent::PictureInPicture);
                                    })),
                            )
                        })
                        .child(
                            button("close", Icon::Close, "Close (Esc)", CORNER, 24.0)
                                .when(is_pip, InteractiveElement::occlude)
                                .absolute()
                                .top_0()
                                .right_0()
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(PlayerEvent::Close);
                                })),
                        ),
                )
            })
            // Picture-in-picture shows nothing but the picture until the mouse is over it.
            .children(status.filter(|_| !is_pip || opacity > 0.0).map(|status| {
                div()
                    .when(is_pip, |bar| bar.occlude().opacity(opacity))
                    .absolute()
                    .left(px(layout.side))
                    .right(px(layout.side))
                    .bottom(px(PROGRESS_BOTTOM))
                    .when(self.has_progress_bar(), |bar| bar.child(self.render_progress(status, layout, window, cx)))
            }))
    }

    fn render_mini_controls(&self, status: &Status, layout: &Layout, cx: &Context<Self>) -> AnyElement {
        let (is_ad, is_pip) = (self.is_ad(), self.is_pip());
        let button = |id, icon, label: KeyHint, size, icon_size| {
            button(id, icon, label, size, icon_size).when(is_pip, InteractiveElement::occlude)
        };
        let (icon, label) = self.play_look(status);
        let play = button("play", icon, label, PLAY, PLAY).on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.toggle_playing(cx);
        }));
        let previous =
            button("previous", Icon::Previous, ("Previous", Shortcut::PreviousVideo).into(), NEIGHBOUR, NEIGHBOUR)
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PlayerEvent::Previous);
                }));
        let next = button("next", Icon::Next, ("Next", Shortcut::NextVideo).into(), NEIGHBOUR, NEIGHBOUR).on_click(
            cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(PlayerEvent::Next);
            }),
        );
        let slot = || div().size(px(NEIGHBOUR));
        let time = if self.is_live() {
            self.render_mini_live_badge(status, layout, cx).into_any_element()
        } else {
            format!("{} / {}", clock(self.shown_position(status)), clock(self.duration())).into_any_element()
        };
        // The preview needs their place.
        let has_preview = self.previewed_time().is_some();

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(if is_pip { 0.0 } else { ROUNDING }))
            .bg(self.whole_backdrop(0.5))
            .when(!has_preview, |controls| {
                controls.child(
                    div()
                        .w(px(ROW.min(layout.width * ROW_SHARE)))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(slot().when(!is_ad && self.has_previous, |slot| slot.child(previous)))
                        .child(play)
                        .child(slot().when(!is_ad, |slot| slot.child(next))),
                )
            })
            .when(!is_ad && !has_preview, |controls| {
                controls.child(
                    div()
                        .absolute()
                        .left(px(layout.side))
                        .bottom(px(layout.bar + 4.0))
                        .text_size(px(layout.text))
                        .font_weight(FontWeight::MEDIUM)
                        .child(time),
                )
            })
            .into_any_element()
    }
}

fn button(id: &'static str, icon: Icon, label: impl Into<KeyHint>, size: f32, icon_size: f32) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(|style| style.bg(white(0.1)))
        .cursor_pointer()
        .tooltip(label.into().tooltip())
        .child(icon.view(icon_size, white(1.0)))
}
