use std::sync::Arc;
use std::time::Instant;

use ferristube_backend::saved_playback::filter;
use ferristube_backend::{Hdr, Screen as Picture, Word, word};
use ferristube_gpui_sys::{Filter, paint_filtered_video, shows_hdr};
use ferristube_phone_sys::keep_gestures;
use ferristube_player::Stats;
use ferristube_ui::motion::{APPEAR, Transition, VANISH};
use ferristube_ui::theme::{Theme, black, white};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Corners, Direction, Div, Edges, Img, Move, ObjectFit, Pixels, Point, Role,
    SharedString, Stateful, Window, canvas, div, img, moved, point, px, rgb, size, unread,
};

use super::controls::{HIDE, REACH, REACH_BELOW, SHOW, TURNS, layout};
use super::place::{Place, RADIUS, Screen, Spot};
use super::zoom::enlarged;
use super::{Player, PlayerEvent, Stage};
use crate::account::Deed;
use crate::letters::Grows;
use crate::piece::{filled, filled_while};
use crate::press::Touchable;
use crate::video_row::ASPECT;

// Over the picture behind the words about what went wrong.
const TROUBLE_DIM: f32 = 0.7;
// The buttons of the small player come over the last part of its way.
const SMALL_BUTTONS: f32 = 0.15;
// Of the controls to the edges of the screen, in full screen.
pub const FULL_EDGE: f32 = 12.0;
// While the page scrolls over an upright video, the system only hears of the bar's place every now and then.
const BAR_STEP: f32 = 16.0;

impl Player {
    fn render_trouble(&self, message: SharedString, is_small: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        div()
            .absolute()
            .inset_0()
            .bg(black(TROUBLE_DIM))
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
                let again = trouble_button("try-again", "Try again");
                let again = again.on_click(cx.listener(|this, _, _, cx| this.try_again(cx)));
                let sign_in = matches!(self.stage, Stage::Failed { needs_sign_in: true, .. }).then(|| {
                    let ask = cx.listener(|_, _, _, cx| cx.emit(PlayerEvent::Needs(Deed::Watch)));
                    trouble_button("sign-in", word(Word::SignIn, cx)).on_click(ask)
                });
                trouble.child(div().flex().gap_2().children(sign_in).child(again))
            })
    }

    // Until the video has a picture of its own. The list has just shown this one, so it's there at once.
    fn render_poster(&self, radius: Pixels, cx: &App) -> Option<Img> {
        if self.has_picture {
            return None;
        }
        let picture = self.video.as_ref()?.look(cx).1?;
        Some(img(picture).absolute().inset_0().size_full().rounded(radius).object_fit(ObjectFit::Contain))
    }

    fn trouble(&self) -> Option<SharedString> {
        match &self.stage {
            Stage::Failed { message, .. } => Some(message.clone()),
            Stage::Video if self.status().is_some_and(|status| status.error.is_some()) => Some(match self.is_saved() {
                true => "This download stopped playing. Try again, or download it again.".into(),
                false => "The video stopped loading. Check your connection and try again.".into(),
            }),
            _ => None,
        }
    }

    fn render_video(&self, spot: Spot, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let safe = window.insets().safe_area;
        let status = self.status();
        let trouble = self.trouble();
        let is_whole = spot.shown == 1.0;
        let is_small = spot.shown == 0.0;
        let opacity = if is_whole && !self.place.is_filling() { self.controls.value() } else { 0.0 };
        let waits = trouble.is_none() && self.is_slow();
        let is_ad = matches!(self.stage, Stage::Ad);
        let bounds = spot.picture;
        let look = filter(self.look.filters);
        let zoom = (self.zoom.scale, self.zoom.away);
        let radius = spot.radius;
        // On the page, the picture begins below the clock, and the corners of the screen are far away.
        // The camera is only on one side, but the controls keep their middle.
        let side = safe.left.max(safe.right);
        let room = if self.is_full() { Edges { left: side, right: side, ..safe } } else { Edges::default() };
        let edge = if self.is_full() { px(FULL_EDGE) } else { px(0.0) };
        let low = px(layout(self.is_full()).bar);
        let is_plain = is_whole && trouble.is_none() && !is_ad;
        // In full screen, only the picture shows once the controls are gone.
        let has_bar = trouble.is_none()
            && (is_small || is_whole && (is_ad || self.is_full() && (opacity > 0.0 || self.is_jumping())));
        let captions = is_plain.then(|| self.render_captions(bounds)).flatten();
        // Precise seeking has buttons of its own.
        let controls = if self.is_precise() { 0.0 } else { opacity * (1.0 - self.precise.shown()) };
        let around = Edges { left: room.left + edge, right: room.right + edge, ..room };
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
            // In full screen, the sides that the picture leaves free.
            .children((is_whole && self.is_full()).then(|| self.render_glow(bounds, cx)).flatten())
            .children(self.render_poster(radius, cx))
            .children(self.picture().cloned().map(|screen| {
                canvas(|_, _, _| (), move |bounds, (), window, _| paint(screen, bounds, radius, look, zoom, window))
                    .absolute()
                    .size_full()
            }))
            .children(self.render_cover())
            .children(self.render_slate_picture(radius))
            .when(spot.shown > 0.0, |video| video.child(self.page_area(cx)))
            .when(is_plain, |video| {
                video.children(self.render_end_screen(bounds.size, window, cx)).children(self.render_teaser(
                    bounds.size,
                    window,
                    cx,
                ))
            })
            .when(is_plain, |video| video.child(self.zoom_area(cx)).children(self.render_zoom(room.top, opacity, cx)))
            .when(is_plain, |video| video.children(self.render_jump()))
            .when(is_plain && self.is_fast(), |video| video.child(Self::render_hold()))
            .when(waits, |video| {
                let size = f32::from(bounds.size.height) / 3.0;
                video.child(Self::render_spinner(size)).children(self.render_countdown(size, is_small))
            })
            .when(controls > 0.0 && !is_ad && trouble.is_none() && !self.is_counting_down(), |video| {
                video.child(self.render_controls(status.as_ref(), controls, around, cx))
            })
            .when(self.prepares && is_plain, |video| {
                // Far away, where nobody sees or touches them.
                let shift = point(px(0.0), -bounds.size.height * 4.0);
                let away = Move { shift, takes_touches: false, ..Move::default() };
                let controls = self.render_controls(status.as_ref(), 0.0, around, cx);
                video.child(moved(div().absolute().size_full().child(controls), away))
            })
            .when(is_plain && self.may_jump(), |video| video.child(self.page_area(cx)))
            .children(self.render_slate(
                Edges { left: room.left + edge, right: room.right + edge, bottom: room.bottom + edge, ..room },
                !is_whole,
                cx,
            ))
            .children(captions)
            .children(is_plain.then(|| self.render_precise(around, cx)).flatten())
            .children(
                (is_plain && !self.is_precise())
                    .then(|| self.render_prompt(room.right + edge, room.bottom, cx))
                    .flatten(),
            )
            .when(spot.shown < SMALL_BUTTONS && self.place.aside().is_none(), |video| {
                let opacity = 1.0 - spot.shown / SMALL_BUTTONS;
                video.child(div().absolute().inset_0().opacity(opacity).child(self.render_small(status.as_ref(), cx)))
            })
            .when(is_ad && (is_whole || is_small), |video| video.children(self.render_ad(is_whole, cx)))
            .children(trouble.clone().map(|message| self.render_trouble(message, !is_whole, cx)))
            .children(status.as_ref().filter(|_| has_bar).map(|status| {
                // Within the round corners, and in full screen within the screen's.
                let (left, right) = match is_small {
                    true => (px(RADIUS), px(RADIUS)),
                    false => (room.left + edge, room.right + edge),
                };
                let width = bounds.size.width - left - right;
                self.render_bar(status, opacity, bounds.origin.x + left, width, cx)
                    .left(left)
                    .w(width)
                    .bottom(if is_small { px(0.0) } else { room.bottom + low })
                    .when(self.is_full() && !is_ad && !self.is_jumping(), |bar| bar.opacity(opacity))
            }))
            .children(
                (is_plain && self.is_full() && controls > 0.0)
                    .then(|| {
                        let width = bounds.size.width - room.left - room.right - edge * 2.0;
                        let handles = self.render_handles(width, cx)?;
                        Some(handles.left(room.left + edge).w(width).bottom(room.bottom + low).opacity(controls))
                    })
                    .flatten(),
            )
            .children(
                is_plain
                    .then(|| {
                        let width = bounds.size.width - room.left - room.right - edge * 2.0;
                        Some(self.render_preview(width, cx)?.left(room.left + edge).mb(room.bottom + low))
                    })
                    .flatten(),
            )
            .when(is_whole, |video| video.children(self.render_up_next(cx)))
            .children(self.place.aside().filter(|_| is_small).map(|side| self.render_handle(side, cx)))
    }

    // On the page, it's halfway over the edge between the video and what is below, where the video can't draw it.
    fn render_page_bar(&self, spot: Spot, cx: &Context<Self>) -> Option<Div> {
        let is_filling = self.place.is_filling();
        let is_there = spot.shown == 1.0 && !self.is_full() && !is_filling && !matches!(self.stage, Stage::Ad);
        if !is_there || self.trouble().is_some() {
            return None;
        }
        let picture = spot.picture;
        let (width, opacity) = (picture.size.width, self.controls.value());
        let above_film = 1.0 - self.precise.shown();
        let bar = self.render_bar(&self.status()?, opacity, picture.left(), width, cx);
        let handles = (opacity > 0.0 && !self.is_precise()).then(|| self.render_handles(width, cx)).flatten();
        let height = picture.size.height - self.film_below_bar();
        let place = div().absolute().left(picture.left()).top(picture.top()).w(width).h(height);
        let place = place.direction(Direction::LeftToRight).text_color(white(1.0)).child(bar);
        Some(place.children(handles.map(|handles| handles.opacity(opacity * above_film))))
    }

    // The bar goes from edge to edge, where a finger would else begin the system's way back.
    fn keep_bar(&mut self, spot: Spot, window: &Window) {
        let is_seekable = matches!(self.stage, Stage::Video) && self.can_seek() && self.trouble().is_none();
        let is_there = is_seekable && spot.shown == 1.0 && (!self.is_full() || self.are_controls_up());
        let area = is_there.then(|| {
            let (safe, scale) = (window.insets().safe_area, window.scale_factor());
            let picture = spot.picture;
            let bar = picture.bottom() - if self.is_full() { safe.bottom + px(layout(true).bar) } else { px(0.0) };
            let bar = if self.place.tall.is_between() { px((bar / px(BAR_STEP)).round() * BAR_STEP) } else { bar };
            let (above, below) = self.reach_of_film();
            #[expect(clippy::cast_possible_truncation, reason = "a screen isn't that large")]
            let pixels = |side: Pixels| (f32::from(side) * scale).round() as i32;
            [picture.left(), bar - px(REACH + above), picture.right(), bar + px(REACH_BELOW + below)].map(pixels)
        });
        if self.kept != area {
            self.kept = area;
            keep_gestures(area);
        }
    }

    // Auto takes the quality that fits the largest place that the video had.
    fn want_rows(&mut self, rows: f32) {
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a screen isn't that tall")]
        let rows = rows.round() as u32;
        if rows > self.rows || self.content.is_none() {
            self.rows = rows;
        }
    }

    // YouTube counts the shorter side of the picture.
    fn rows_in(&self, place: Bounds<Pixels>) -> f32 {
        let (width, height) = (f32::from(place.size.width), f32::from(place.size.height));
        match self.upright_aspect() {
            Some(aspect) => width.min(height * aspect),
            None => height.min(width / ASPECT),
        }
    }

    // Upright and square videos get a taller place. Until the next one is known, that stays as it is.
    fn follow_shape(&mut self, space: Screen, cx: &mut Context<Self>) {
        let extra = match self.stage {
            Stage::Loading => self.place.tall.extra(),
            Stage::Video => self.upright_aspect().map_or(px(0.0), |aspect| Place::extra(aspect, space)),
            Stage::Ad | Stage::Upcoming(_) | Stage::Failed { .. } => px(0.0),
        };
        if extra != self.place.tall.extra() {
            // The page can't be laid out again within the same frame, and both have to change at once.
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| {
                    this.place.unfold(extra, cx);
                    this.watch.update(cx, |watch, cx| watch.make_room(extra, cx));
                    cx.notify();
                });
            });
        }
        let watch = self.watch.read(cx);
        self.place.tall.follow(watch.room_left(), watch.covered());
    }

    // The first time that the controls come up, all of their icons and letters have to be drawn, which takes longer than a
    // frame has. So that happens before, while nothing moves.
    fn prepare_controls(&mut self) {
        let is_shown = self.controls.value() > 0.0;
        let can = self.has_picture && matches!(self.stage, Stage::Video) && self.place.is_whole();
        let place = usize::from(self.is_full());
        let is_known = &mut self.are_prepared[place];
        self.prepares = can && !is_shown && !*is_known && !self.place.is_moving();
        *is_known |= self.prepares || is_shown;
    }

    // An enlarged picture can use more pixels than the screen has.
    pub(super) fn want_sharper(&mut self, window: &Window, cx: &mut Context<Self>) {
        let rows = self.rows_in(self.place.whole(self.space(window))) * window.scale_factor();
        self.want_rows(rows * self.zoom.scale);
        self.wake(cx);
    }

    // Returns whether something on the video still moves.
    fn animate(&mut self, window: &Window, cx: &App) -> bool {
        let is_up = self.are_controls_up();
        let (to, time, curve) = if is_up { (1.0, SHOW, APPEAR) } else { (0.0, HIDE, VANISH) };
        self.controls.go(to, time, curve);
        let icon = self.play_icon(self.status().as_ref()).0;
        if self.play_icons.0 != icon {
            self.play_icons = (icon, self.play_icons.0);
            // Nobody sees it turn while the controls are away.
            self.turned = Transition::at(if is_up && !cx.reduce_motion() { 0.0 } else { 1.0 });
            self.turned.go(1.0, TURNS, APPEAR);
        }
        self.place.settle();
        let values =
            [&self.controls, &self.turned, &self.grip, self.precise.value(), self.replays.value(), &self.chat.shown];
        let is_moving = values.into_iter().any(Transition::is_running) || self.place.is_moving();
        if is_moving {
            window.request_motion_frame();
        }
        self.prepare_controls();
        is_moving || self.prepares
    }

    pub(super) fn render_over(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page = div().relative().size_full();
        let Some(spot) = self.spot else { return page.into_any_element() };
        page.child(self.render_video(spot, window, cx)).children(self.render_page_bar(spot, cx)).into_any_element()
    }
}

// How many times as large, and how far away.
type Zoomed = (f32, Point<Pixels>);

fn trouble_button(id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .occlude()
        .tall(36.0)
        .px_4()
        .flex()
        .items_center()
        .rounded_full()
        .bg(white(0.15))
        .lights_up_in(white(1.0))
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

fn paint(
    screen: Arc<Picture>,
    bounds: Bounds<Pixels>,
    radius: Pixels,
    look: Filter,
    zoom: Zoomed,
    window: &mut Window,
) {
    let area = picture_in(bounds, &screen.playback.stats());
    let area = if zoom.0 > 1.0 { enlarged(area, zoom.0, zoom.1) } else { area };
    let radius = if area.size.width + px(1.0) < bounds.size.width { px(0.0) } else { radius };
    paint_filtered_video(window, area, Corners::all(radius), look, screen);
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_hdr = shows_hdr(window);
        self.hdr = Hdr::new(is_hdr, is_hdr);
        self.follow_full(window, cx);
        self.follow_chat(window, cx);
        let page = div().relative().size_full();
        if self.place.is_gone() {
            self.video = None;
        }
        self.follow_page(cx);
        self.follow_facing(window, cx);
        if self.video.is_none() {
            if self.kept.take().is_some() {
                keep_gestures(None);
            }
            return page;
        }
        let is_moving = self.animate(window, cx);
        self.waits_since =
            self.is_waiting(self.status().as_ref()).then(|| self.waits_since.unwrap_or_else(Instant::now));
        self.schedule_frame(window, cx);
        self.load_preview(window, cx);
        // Above other apps, there's only room for the picture.
        if self.outside.is_small {
            let look = filter(self.look.filters);
            return page.occlude().bg(rgb(0x000000)).children(self.picture().cloned().map(|screen| {
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| paint(screen, bounds, px(0.0), look, (1.0, Point::default()), window),
                )
                .size_full()
            }));
        }
        let space = self.space(window);
        self.follow_shape(space, cx);
        let whole = self.place.whole(space);
        self.want_rows(self.rows_in(whole) * window.scale_factor());
        let spot = self.place.spot(space);
        self.keep_bar(spot, window);
        let is_same = self.spot.replace(spot) == Some(spot) && !is_moving;
        self.bar_pixels = f64::from(spot.picture.size.width) * f64::from(window.scale_factor());
        let theme = cx.global::<Theme>().clone();
        let beside = self.beside(window);
        self.watch.update(cx, |watch, _| watch.stand_beside(beside));
        let is_covered =
            whole.right() + space.chat + px(1.0) > space.size.width && whole.bottom() + px(1.0) >= space.size.height;
        let has_page = spot.page > 0.0 && !is_covered;
        let is_lit = has_page && spot.shown == 1.0 && self.has_glow(cx);
        if self.watch.read(cx).is_seen_through() != is_lit {
            // Nobody would hear of a change while this is drawn.
            let watch = self.watch.clone();
            cx.defer(move |cx| watch.update(cx, |watch, cx| watch.show_through(is_lit, cx)));
        }
        let about = has_page.then(|| {
            // It's laid out in its place, and only shown elsewhere on the way. So it isn't drawn again for the video's clock,
            // and not for a step of that way either.
            let watch = filled(&self.watch);
            let top = if beside.is_some() { space.safe.top } else { Place::page_top(space) };
            let below = div()
                .absolute()
                .top(top)
                .h(space.size.height - top)
                .left(space.safe.left)
                .right(space.safe.right)
                .child(watch);
            let pulled = spot.picture.bottom().max(whole.bottom()) - whole.bottom();
            let shift = point(px(0.0), pulled + self.place.page_shift(space));
            div()
                .absolute()
                .top(spot.below)
                .left_0()
                .size_full()
                .occlude()
                .child(div().absolute().size_full().opacity(spot.page).bg(theme.background))
                .children((spot.shown == 1.0).then(|| self.render_glow(spot.picture, cx)).flatten())
                .child(unread(
                    moved(below, Move { shift, opacity: spot.page, ..Move::default() }),
                    !self.place.is_whole(),
                ))
        });
        page.opacity(spot.opacity)
            .children(about)
            .child(div().absolute().inset_0().child(filled_while(is_same, &self.over)))
            .children(self.render_chat_beside(window, cx))
    }
}
