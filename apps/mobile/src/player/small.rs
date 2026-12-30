use ferristube_player::Status;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{black, white};
use gpui::prelude::*;
use gpui::{Context, Role, div, px};

use super::controls::button;
use super::place::{HANDLE, Side};
use super::{Player, Stage};

impl Player {
    // Over the small player: play at its top left, close at its top right.
    pub(super) fn render_small(&self, status: Option<&Status>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (icon, label) = self.play_icon(status);
        div()
            .absolute()
            .inset_0()
            .child(self.small_area(cx))
            .when(!matches!(self.stage, Stage::Failed { .. }), |small| {
                small.child(
                    button("small-play", icon, label, 24.0)
                        .size(px(40.0))
                        .bg(black(0.4))
                        .absolute()
                        .top(px(4.0))
                        .left(px(4.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let is_playing = this.is_playing();
                            this.set_playing(!is_playing, cx);
                        })),
                )
            })
            .child(
                button("small-close", Icon::Close, "Close", 24.0)
                    .size(px(40.0))
                    .bg(black(0.4))
                    .absolute()
                    .top(px(4.0))
                    .right(px(4.0))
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
            .aria_label("Bring the video back")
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
