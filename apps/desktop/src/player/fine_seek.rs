use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Bounds, ContentMask, Context, Corners, Div, FontWeight, Pixels, Size, Window, canvas, div, point, px, relative,
    rgb, size,
};

use super::controls::clock;
use super::layout::Layout;
use super::text_shadow::{AROUND, shadowed};
use super::view::{PlayerView, Shape};
use crate::icons::Icon;
use crate::motion::Transition;
use crate::slider::slide_area;
use crate::theme::{black, white};
use crate::tooltip::tooltip;

const TALL: f32 = 90.0;
const CURSOR: f32 = 3.0;
const PLAY: f32 = 35.0;
const DISMISS: f32 = 25.0;
// From the top of the strip. The progress bar lies between.
const TIME_BOTTOM: f32 = 14.0;
const PLAY_BOTTOM: f32 = 18.0;
const DISMISS_BOTTOM: f32 = 18.0;
const DISMISS_RIGHT: f32 = 10.0;
const TIME_LINE: f32 = 16.0;
const PILL_TEXT: f32 = 13.0;
const LARGE: f32 = 0.4;
const LARGE_DELAY: Duration = Duration::from_millis(200);

// The strip of pictures under the progress bar.
pub struct FineSeek {
    pub is_open: bool,
    // How far a drag has pulled it up, until it is open.
    pub pull: f32,
    // Where the video was when it opened, and whether it was playing.
    pub start: f64,
    pub resumes: bool,
    pub shown: Transition,
}

impl Default for FineSeek {
    fn default() -> Self {
        Self { is_open: false, pull: 0.0, start: 0.0, resumes: false, shown: Transition::at(0.0) }
    }
}

pub struct Scale {
    interval: f64,
    pub tile: Size<f32>,
}

impl Scale {
    pub fn seconds(&self, distance: f32) -> f64 {
        f64::from(distance / self.tile.width) * self.interval
    }

    fn distance(&self, seconds: f64) -> f32 {
        (seconds / self.interval) as f32 * self.tile.width
    }

    // What the pictures in a strip around this time are of.
    pub fn times(&self, time: f64, width: f32) -> impl Iterator<Item = f64> + use<> {
        let (middle, interval) = ((time / self.interval).round() as i64, self.interval);
        let half = (width / self.tile.width / 2.0).ceil() as i64 + 1;
        ((middle - half).max(0)..=middle + half).map(move |index| index as f64 * interval)
    }
}

impl PlayerView {
    pub(super) fn is_fine(&self) -> bool {
        self.progress.fine.is_open
    }

    // Nothing for a video without pictures.
    pub(super) fn fine_scale(&self) -> Option<Scale> {
        let storyboard = self.content.as_ref()?.player.storyboard.as_ref().filter(|_| !self.is_small())?;
        let tile = storyboard.tile(0.0, u32::MAX)?;
        let width = TALL * tile.width as f32 / tile.height as f32;
        Some(Scale { interval: storyboard.interval(u32::MAX)?, tile: size(width, TALL) })
    }

    // Of the buttons under the progress bar, or of the strip in their place.
    pub(super) fn row_height(&self, layout: &Layout) -> f32 {
        let shown = self.progress.fine.shown.value();
        if shown == 0.0 {
            return layout.bar;
        }
        let height = self.fine_scale().map_or(layout.bar, |scale| scale.tile.height);
        layout.bar + (height - layout.bar) * shown
    }

    pub(super) fn close_fine(&mut self, cx: &mut Context<Self>) {
        if self.is_fine() {
            self.progress.fine.is_open = false;
            if self.progress.fine.resumes {
                self.set_playing(true, cx);
            }
            cx.notify();
        }
    }

    // Goes back to where the strip was opened. Returns false if it wasn't open.
    pub(super) fn leave_fine(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_fine() {
            return false;
        }
        self.seek(self.progress.fine.start, cx);
        self.set_playing(true, cx);
        cx.notify();
        true
    }

    // The picture over the whole video, until the video itself has caught up.
    pub(super) fn wants_large_preview(&self) -> bool {
        self.shape == Shape::Page
            // Those pictures have everything around the person in one.
            && !self.is_sphere()
            && (self.progress.has_been_dragged_for(LARGE_DELAY)
                || (self.is_fine() && self.screen().is_some_and(|screen| screen.playback.is_picture_pending())))
    }

    pub(super) fn render_large_preview(&self, radius: Pixels) -> Option<impl IntoElement + use<>> {
        let picture = self.preview.picture.clone().filter(|_| self.wants_large_preview())?;
        let place = self.glow.place.clone();
        let paint = move |_, (), window: &mut Window, _: &mut _| {
            let Some(place) = place.get() else { return };
            let is_filling = place.picture == place.player;
            let corners = if is_filling { Corners::all(radius) } else { Corners::default() };
            picture.paint(place.picture, corners, window);
        };
        let picture = canvas(|_, _, _| (), paint).absolute().inset_0().opacity(LARGE);
        Some(div().absolute().inset_0().rounded(radius).bg(black(1.0)).child(picture))
    }

    // Where chapters start, the strip has their titles.
    fn render_chapter_titles(&self, position: f64, scale: &Scale, width: f32) -> Vec<Div> {
        let starts = self.facts.chapters.iter().map(|chapter| {
            let time = (chapter.start / scale.interval).round() * scale.interval;
            (width / 2.0 + scale.distance(time - position) - scale.tile.width / 2.0, chapter.title.clone())
        });
        let titles = starts.filter(|&(left, _)| left > -scale.tile.width && left < width).map(|(left, title)| {
            div()
                .absolute()
                .left(px(left))
                .top_0()
                .w(px(scale.tile.width))
                .h(px(scale.tile.height))
                .px(px(15.0))
                .flex()
                .items_center()
                .justify_center()
                .bg(black(0.5))
                .text_size(px(12.0))
                .font_weight(FontWeight::BOLD)
                .child(div().truncate().child(title))
        });
        titles.collect()
    }

    pub(super) fn render_strip(&self, position: f64, layout: &Layout, cx: &Context<Self>) -> Option<Div> {
        let scale = self.fine_scale()?;
        let (cells, tile, interval) = (self.preview.strip.clone(), scale.tile, scale.interval);
        let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut _| {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                for cell in cells.borrow().iter() {
                    let Some(picture) = &cell.picture else { continue };
                    let distance = ((cell.time - position) / interval) as f32 * tile.width;
                    let left = bounds.center().x + px(distance - tile.width / 2.0);
                    let area = Bounds::new(point(left, bounds.top()), size(px(tile.width), px(tile.height)));
                    picture.paint(area, Corners::default(), window);
                }
            });
        };
        let (this, width) = (cx.weak_entity(), layout.width - 2.0 * layout.side);
        let is_held = self.progress.holds_strip();
        let height = tile.height * self.progress.fine.shown.value();
        let button = |id, label, size: f32, icon: Icon, icon_size: f32| {
            div()
                .id(id)
                .absolute()
                .size(px(size))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .tooltip(tooltip(label))
                // Pressing it doesn't move the strip.
                .occlude()
                .child(icon.view(icon_size, white(1.0)))
        };
        let strip = div()
            .relative()
            .h(px(height))
            .overflow_hidden()
            .when(is_held, Styled::cursor_grabbing)
            .when(!is_held, Styled::cursor_grab)
            .child(canvas(|_, _, _| (), paint).absolute().inset_0())
            .children(self.render_chapter_titles(position, &scale, width))
            .child(div().absolute().left(relative(0.5)).top_0().w(px(CURSOR)).h_full().bg(rgb(0xeeeeee)))
            .child(slide_area(is_held, false, move |slide, window, cx| {
                let _ = this.update(cx, |this, cx| this.on_strip_slide(slide, width, window, cx));
            }));
        let time = || div().flex().justify_center().font_weight(FontWeight::MEDIUM).child(clock(position));
        Some(
            div()
                .relative()
                .h(px(self.row_height(layout)))
                .child(strip)
                .when(self.is_fine() && !self.progress.is_pointed_at(), |row| {
                    let time = shadowed(AROUND, 0.5, time).text_size(px(PILL_TEXT));
                    row.child(div().absolute().left_0().right_0().top(px(-TIME_BOTTOM - TIME_LINE)).child(time))
                })
                .when(self.is_fine(), |row| {
                    let play = button("play-from-here", "Play from this position", PLAY, Icon::Play, 24.0);
                    let dismiss = button("leave-strip", "Exit precise seeking (Esc)", DISMISS, Icon::Close, 24.0);
                    row.child(play.left_0().top(px(-PLAY_BOTTOM - PLAY)).on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_playing(true, cx);
                    })))
                    .child(
                        dismiss.right(px(DISMISS_RIGHT)).top(px(-DISMISS_BOTTOM - DISMISS)).on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                this.leave_fine(cx);
                            },
                        )),
                    )
                }),
        )
    }
}
