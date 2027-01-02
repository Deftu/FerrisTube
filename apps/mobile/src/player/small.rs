use ferristube_backend::{Word, word};
use ferristube_player::Status;
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{black, white};
use gpui::prelude::*;
use gpui::{Context, Div, Role, SharedString, Stateful, div, px};

use super::controls::BUTTON;
use super::place::{HANDLE, Side};
use super::{Player, Stage};
use crate::press::Touchable;
use crate::touch::pinch_area;

// Measured in YouTube's app, except for the icon.
const CIRCLE: f32 = 37.0;
const ICON: f32 = 24.0;

// A dark circle in the middle of a larger place for the finger.
fn corner(id: &'static str, icon: Icon, label: impl Into<SharedString>) -> Stateful<Div> {
    let circle = div().size(px(CIRCLE)).flex().items_center().justify_center().rounded_full().bg(black(0.4));
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .occlude()
        .absolute()
        .top_0()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .lights_up_in(white(1.0))
        .child(circle.child(icon.view(ICON, white(1.0))))
}

impl Player {
    // Over the small player: play at its top left, close at its top right.
    pub(super) fn render_small(&self, status: Option<&Status>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (icon, label) = self.play_icon(status);
        let this = cx.weak_entity();
        let pinch = pinch_area(&self.small_pinch, move |pinch, window, cx| {
            let _ = this.update(cx, |this, cx| this.on_small_pinch(pinch, window, cx));
        });
        div()
            .absolute()
            .inset_0()
            .child(self.small_area(cx))
            .child(pinch)
            .when(!matches!(self.stage, Stage::Failed { .. } | Stage::Upcoming(_)), |small| {
                let play = corner("small-play", icon, label.get()).left_0().on_click(cx.listener(|this, _, _, cx| {
                    let is_playing = this.is_playing();
                    this.set_playing(!is_playing, cx);
                }));
                small.child(play)
            })
            .child(
                corner("small-close", Icon::Close, word(Word::Close, cx))
                    .right_0()
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            )
    }

    // What shows of a small player that was put aside.
    pub(super) fn render_handle(&self, side: Side, cx: &Context<Self>) -> impl IntoElement + use<> {
        let icon = match side {
            Side::Left => Icon::Forward,
            Side::Right => Icon::Back,
        };
        div()
            .id("bring-back")
            .role(Role::Button)
            .aria_label(text::player::BRING_BACK.get())
            .absolute()
            .top_0()
            .h_full()
            .w(px(HANDLE))
            .map(|handle| if side == Side::Left { handle.right_0() } else { handle.left_0() })
            .flex()
            .items_center()
            .justify_center()
            .bg(black(0.7))
            .on_click(cx.listener(|this, _, _, cx| this.bring_back(cx)))
            .occlude()
            .child(icon.view(20.0, white(1.0)))
    }
}
