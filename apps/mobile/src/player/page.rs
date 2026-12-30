use std::sync::Arc;

use ferristube_backend::{Hdr, Screen as Picture};
use ferristube_gpui_sys::{paint_video, shows_hdr};
use ferristube_player::Stats;
use ferristube_ui::motion::{APPEAR, VANISH};
use ferristube_ui::theme::{Theme, white};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Corners, Direction, Div, Edges, Pixels, Role, SharedString, Stateful, StyleRefinement, Window,
    canvas, div, px, rgb, size,
};

use super::controls::{HIDE, SHOW};
use super::place::{RADIUS, Spot};
use super::{Player, PlayerEvent, Stage};
use crate::account::Deed;
use crate::video_row::ASPECT;

// The page under the video has faded away once the video went this much of its way down.
const FADED: f32 = 0.6;
// Of the controls to the edges of the screen, in full screen.
const FULL_EDGE: f32 = 12.0;

impl Player {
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
                let again = trouble_button("try-again", "Try again").on_click(cx.listener(|this, _, _, cx| {
                    this.start = this.status().map_or(this.start, |status| status.position);
                    this.load(cx);
                }));
                let sign_in = matches!(self.stage, Stage::Failed { needs_sign_in: true, .. }).then(|| {
                    let ask = cx.listener(|_, _, _, cx| cx.emit(PlayerEvent::Needs(Deed::Watch)));
                    trouble_button("sign-in", "Sign in").on_click(ask)
                });
                trouble.child(div().flex().gap_2().children(sign_in).child(again))
            })
    }

    fn trouble(&self) -> Option<SharedString> {
        match &self.stage {
            Stage::Failed { message, .. } => Some(message.clone()),
            Stage::Video if self.status().is_some_and(|status| status.error.is_some()) => {
                Some("The video stopped loading. Check your connection and try again.".into())
            }
            _ => None,
        }
    }

    fn render_video(&self, spot: Spot, safe: Edges<Pixels>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let status = self.status();
        let trouble = self.trouble();
        let is_whole = spot.shown == 1.0;
        let is_small = spot.shown == 0.0;
        let opacity = if is_whole { self.controls.value() } else { 0.0 };
        let waits = trouble.is_none() && self.is_waiting(status.as_ref());
        let is_ad = matches!(self.stage, Stage::Ad);
        let bounds = spot.picture;
        let radius = spot.radius;
        // On the page, the picture begins below the clock, and the corners of the screen are far away.
        let room = if self.is_full() { safe } else { Edges::default() };
        let edge = if self.is_full() { px(FULL_EDGE) } else { px(0.0) };
        let is_plain = is_whole && trouble.is_none() && !is_ad;
        // In full screen, only the picture shows once the controls are gone.
        let has_bar = trouble.is_none() && (is_whole || is_small) && (!self.is_full() || is_ad || opacity > 0.0);
        let captions = is_plain.then(|| self.render_captions(bounds)).flatten();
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
            .when(is_plain, |video| video.children(self.render_jump(bounds.size.height)))
            .when(is_plain && self.is_fast(), |video| video.child(Self::render_hold()))
            .when(waits, |video| video.child(Self::render_spinner(f32::from(bounds.size.height) / 3.0)))
            .when(opacity > 0.0 && !is_ad && trouble.is_none() && !self.is_counting_down(), |video| {
                video.child(self.render_controls(status.as_ref(), opacity, room.map(|side| *side + edge), cx))
            })
            .children(captions)
            .children(is_plain.then(|| self.render_prompt(room.right + edge, room.bottom + edge, cx)).flatten())
            .when(is_small && self.place.aside().is_none(), |video| video.child(self.render_small(status.as_ref(), cx)))
            .when(is_ad && (is_whole || is_small), |video| video.children(self.render_ad(is_whole, cx)))
            .children(trouble.clone().map(|message| self.render_trouble(message, !is_whole, cx)))
            .children(status.as_ref().filter(|_| has_bar).map(|status| {
                // Within the round corners, and in full screen within the screen's.
                let (left, right) = match is_small {
                    true => (px(RADIUS), px(RADIUS)),
                    false => (room.left + edge, room.right + edge),
                };
                let width = bounds.size.width - left - right;
                self.render_bar(status, opacity > 0.0, bounds.origin.x + left, width, cx)
                    .left(left)
                    .w(width)
                    .bottom(if is_small { px(0.0) } else { room.bottom + edge })
                    .when(self.is_full() && !is_ad, |bar| bar.opacity(opacity))
            }))
            .when(is_whole, |video| video.children(self.render_up_next(cx)))
            .children(self.place.aside().filter(|_| is_small).map(|side| self.render_handle(side, cx)))
    }

    // Auto takes the quality that fits the largest place that the video had.
    fn want_rows(&mut self, rows: f32) {
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a screen isn't that tall")]
        let rows = rows.round() as u32;
        if rows > self.rows || self.content.is_none() {
            self.rows = rows;
        }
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

fn trouble_button(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .occlude()
        .h(px(36.0))
        .px_4()
        .flex()
        .items_center()
        .rounded_full()
        .bg(white(0.15))
        .active(|button| button.bg(white(0.3)))
        .child(label)
}

pub fn picture_in(area: Bounds<Pixels>, stats: &Stats) -> Bounds<Pixels> {
    if stats.is_sphere || stats.width == 0 || stats.height == 0 {
        return area;
    }
    #[expect(clippy::cast_precision_loss, reason = "no video is that large")]
    let (width, height) = (stats.width as f32, stats.height as f32);
    let scale = (f32::from(area.size.width) / width).min(f32::from(area.size.height) / height);
    Bounds::centered_at(area.center(), size(px(width * scale), px(height * scale)))
}

fn paint(screen: Arc<Picture>, bounds: Bounds<Pixels>, radius: Pixels, window: &mut Window) {
    let area = picture_in(bounds, &screen.playback.stats());
    let radius = if area.size.width + px(1.0) < bounds.size.width { px(0.0) } else { radius };
    paint_video(window, area, Corners::all(radius), screen);
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_hdr = shows_hdr(window);
        self.hdr = Hdr::new(is_hdr, is_hdr);
        self.follow_full(window, cx);
        let page = div().absolute().inset_0();
        if self.place.is_gone() {
            self.video = None;
        }
        if self.video.is_none() {
            return page;
        }
        self.animate(window);
        self.schedule_frame(window, cx);
        // Above other apps, there's only room for the picture.
        if self.outside.is_small {
            return page.occlude().bg(rgb(0x000000)).children(self.picture().cloned().map(|screen| {
                canvas(|_, _, _| (), move |bounds, (), window, _| paint(screen, bounds, px(0.0), window)).size_full()
            }));
        }
        let space = Self::space(window);
        let whole = self.place.whole(space);
        self.want_rows(f32::from(whole.size.height.min(whole.size.width / ASPECT)) * window.scale_factor());
        let spot = self.place.spot(space);
        let theme = cx.global::<Theme>().clone();
        let has_page = spot.shown > 1.0 - FADED && whole.bottom() + px(1.0) < space.size.height;
        let about = has_page.then(|| {
            let top = spot.picture.bottom().max(whole.bottom()) - spot.below;
            // It's only drawn again when it changes, and not for the video's clock.
            let watch = self.watch.clone().cached(StyleRefinement::default().size_full());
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
                        .absolute()
                        .top(top)
                        .h(space.size.height - whole.bottom())
                        .left(space.safe.left)
                        .right(space.safe.right)
                        .child(watch),
                )
        });
        page.opacity(spot.opacity).children(about).child(self.render_video(spot, space.safe, cx))
    }
}
