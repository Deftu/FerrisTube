use std::sync::Arc;

use ferristube_backend::Screen as Picture;
use ferristube_gpui_sys::paint_video;
use ferristube_ui::motion::{APPEAR, VANISH};
use ferristube_ui::theme::{Theme, white};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Corners, Direction, FontWeight, Pixels, Role, SharedString, Window, canvas, div, px, rgb, size,
};

use super::controls::{HIDE, SHOW};
use super::place::{Place, RADIUS, Spot};
use super::{Player, Stage};
use crate::video::Video;
use crate::video_row::avatar;

const SIDE: f32 = 12.0;
// The page under the video has faded away once the video went this much of its way down.
const FADED: f32 = 0.6;

impl Player {
    // What a page about the video begins with. The rest of that page goes below.
    fn render_about(video: &Video, theme: &Theme) -> impl IntoElement + use<> {
        div()
            .p(px(SIDE))
            .flex()
            .flex_col()
            .gap(px(SIDE))
            .child(
                div()
                    .text_size(px(18.0))
                    .line_height(px(24.0))
                    .font_weight(FontWeight::BOLD)
                    .line_clamp(3)
                    .text_ellipsis()
                    .child(video.title.clone()),
            )
            .children((!video.line.is_empty()).then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(SIDE))
                    .children(video.avatar.clone().map(|picture| avatar(Some(picture), 36.0, theme)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.0))
                            .text_color(theme.text_secondary)
                            .child(video.line.clone()),
                    )
            }))
    }

    fn render_trouble(&self, message: SharedString, is_small: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        div()
            .absolute()
            .inset_0()
            .px(px(if is_small { 12.0 } else { 32.0 }))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .text_center()
            .text_size(px(if is_small { 11.0 } else { 14.0 }))
            .line_height(px(if is_small { 14.0 } else { 20.0 }))
            .child(div().w_full().line_clamp(3).child(message))
            .when(!is_small, |trouble| {
                trouble.child(
                    div()
                        .id("try-again")
                        .role(Role::Button)
                        .aria_label("Try again")
                        .occlude()
                        .h(px(36.0))
                        .px_4()
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(white(0.15))
                        .active(|button| button.bg(white(0.3)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start = this.status().map_or(this.start, |status| status.position);
                            this.load(cx);
                        }))
                        .child("Try again"),
                )
            })
    }

    fn trouble(&self) -> Option<SharedString> {
        match &self.stage {
            Stage::Failed(message) => Some(message.clone()),
            Stage::Video if self.status().is_some_and(|status| status.error.is_some()) => {
                Some("The video stopped loading. Check your connection and try again.".into())
            }
            _ => None,
        }
    }

    fn render_video(&self, spot: Spot, cx: &Context<Self>) -> impl IntoElement + use<> {
        let status = self.status();
        let trouble = self.trouble();
        let is_whole = spot.shown == 1.0;
        let is_small = spot.shown == 0.0;
        let opacity = if is_whole { self.controls.value() } else { 0.0 };
        let waits = trouble.is_none() && self.is_waiting(status.as_ref());
        let is_ad = matches!(self.stage, Stage::Ad);
        let bounds = spot.picture;
        let radius = spot.radius;
        div()
            .id("playing")
            .absolute()
            .left(bounds.origin.x)
            .top(bounds.origin.y)
            .w(bounds.size.width)
            .h(bounds.size.height)
            .direction(Direction::LeftToRight)
            .occlude()
            .overflow_hidden()
            .rounded(radius)
            .when(!is_whole, |video| video.shadow_lg())
            .bg(rgb(0x000000))
            .text_color(white(1.0))
            .children(self.picture().cloned().map(|screen| {
                canvas(|_, _, _| (), move |bounds, (), window, _| paint(screen, bounds, radius, window))
                    .absolute()
                    .size_full()
            }))
            .when(spot.shown > 0.0, |video| video.child(self.page_area(cx)))
            .when(waits, |video| video.child(Self::render_spinner(f32::from(bounds.size.height) / 3.0)))
            .when(opacity > 0.0 && !is_ad && trouble.is_none(), |video| {
                video.child(self.render_controls(status.as_ref(), opacity, cx))
            })
            .when(is_small && self.place.aside().is_none(), |video| video.child(self.render_small(status.as_ref(), cx)))
            .when(is_ad && (is_whole || is_small), |video| video.children(self.render_ad(is_whole, cx)))
            .children(trouble.clone().map(|message| self.render_trouble(message, !is_whole, cx)))
            .children(status.as_ref().filter(|_| trouble.is_none() && (is_whole || is_small)).map(|status| {
                // Within the round corners.
                let side = if is_small { RADIUS } else { 0.0 };
                self.render_bar(status, opacity > 0.0, bounds.origin.x, bounds.size.width, cx)
                    .left(px(side))
                    .w(bounds.size.width - px(2.0 * side))
            }))
            .children(self.place.aside().filter(|_| is_small).map(|side| self.render_handle(side, cx)))
    }

    fn animate(&mut self, window: &Window) {
        let is_up = self.are_controls_up();
        let (to, time, curve) = if is_up { (1.0, SHOW, APPEAR) } else { (0.0, HIDE, VANISH) };
        self.controls.go(to, time, curve);
        self.place.settle();
        if self.controls.is_running() || self.place.is_moving() {
            window.request_animation_frame();
        }
    }
}

fn paint(screen: Arc<Picture>, bounds: Bounds<Pixels>, radius: Pixels, window: &mut Window) {
    let stats = screen.playback.stats();
    let area = if stats.is_sphere || stats.width == 0 || stats.height == 0 {
        bounds
    } else {
        #[expect(clippy::cast_precision_loss, reason = "no video is that large")]
        let (width, height) = (stats.width as f32, stats.height as f32);
        let scale = (f32::from(bounds.size.width) / width).min(f32::from(bounds.size.height) / height);
        Bounds::centered_at(bounds.center(), size(px(width * scale), px(height * scale)))
    };
    let radius = if area.size.width + px(1.0) < bounds.size.width { px(0.0) } else { radius };
    paint_video(window, area, Corners::all(radius), screen);
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().inset_0();
        if self.place.is_gone() {
            self.video = None;
        }
        let Some(video) = self.video.clone() else { return page };
        self.animate(window);
        self.schedule_frame(window, cx);
        let space = Self::space(window);
        let spot = self.place.spot(space);
        let theme = cx.global::<Theme>().clone();
        let whole = Place::whole(space);
        let about = (spot.shown > 1.0 - FADED).then(|| {
            div()
                .absolute()
                .top(spot.below)
                .left_0()
                .size_full()
                .occlude()
                .opacity(1.0 - ((1.0 - spot.shown) / FADED).powi(2))
                .bg(theme.background)
                .child(
                    div()
                        .id("about")
                        .absolute()
                        .top(spot.picture.bottom().max(whole.bottom()) - spot.below)
                        .bottom_0()
                        .left(space.safe.left)
                        .right(space.safe.right)
                        .pb(space.safe.bottom)
                        .overflow_y_scroll()
                        .child(Self::render_about(&video, &theme)),
                )
        });
        page.opacity(spot.opacity).children(about).child(self.render_video(spot, cx))
    }
}
