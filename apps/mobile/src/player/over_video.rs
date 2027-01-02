use std::time::{Duration, Instant};

use ferristube_text as text;
use ferristube_ui::icons::Icon;
use gpui::{Bounds, Context, Pixels, Point, Size, Task, Window, point, px};

use super::end_screen::frame;
use super::jump::SECOND_TAP;
use super::page::FULL_EDGE;
use super::{Player, Stage};
use crate::settings::Settings;
use crate::sheet::Entry;

// From the edges of the picture, on the page.
const EDGE: f32 = 8.0;
// A finger that is on its way already was meant for the video, and not for what has just come up below it. Guessed.
const TOO_SOON: Duration = Duration::from_millis(400);

// Something that the channel put over its video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    Teaser,
    HideEndScreen,
    EndCard(usize),
}

// A tap on it that could still be the first of two.
pub struct Pressed {
    over: Over,
    _wait: Task<()>,
}

impl Player {
    // Nothing of it shows while the person does something with the video, so it's never below a button or a finger that
    // seeks.
    pub(super) fn shows_over_video(&self, cx: &Context<Self>) -> bool {
        cx.global::<Settings>().on_phone.has_channel_cards
            && matches!(self.stage, Stage::Video)
            && self.place.is_whole()
            && !self.place.is_filling()
            && !self.are_controls_up()
            && !self.is_jumping()
            && !self.is_fast()
            && !self.zoom.is_on()
            && !self.outside.is_small
    }

    // From the right and the upper edge of the player: on the video, and in full screen away from the camera and the
    // round corners.
    pub(super) fn upper_corner(&self, player: Size<Pixels>, window: &Window) -> Point<Pixels> {
        let video = frame(Bounds::new(Point::default(), player));
        let corner = point(player.width - video.right() + px(EDGE), video.top() + px(EDGE));
        if !self.is_full() {
            return corner;
        }
        let safe = window.insets().safe_area;
        let side = safe.left.max(safe.right) + px(FULL_EDGE);
        point(corner.x.max(side), corner.y.max(safe.top + px(FULL_EDGE)))
    }

    // Belongs in every tick, so that all of it comes and goes in time.
    pub(super) fn pass_over_video(&mut self, cx: &mut Context<Self>) {
        let end_cards = self.due_end_cards(cx);
        let teaser = self.due_teaser(cx);
        if self.end_screen.shown != end_cards || self.cards.shown != teaser {
            if end_cards & !self.end_screen.shown != 0 || teaser.is_some() && self.cards.shown != teaser {
                self.came_over = Some(Instant::now());
            }
            self.end_screen.shown = end_cards;
            self.cards.shown = teaser;
            cx.notify();
        }
    }

    // Returns true if the tap was for something that lies over the video. The whole picture keeps its fingers, so a pull
    // or a second tap can begin there too.
    pub(super) fn tap_over(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) -> bool {
        let over = self.end_screen_at(at, window, cx).or_else(|| self.teaser_at(at, cx));
        let is_too_soon = self.came_over.is_some_and(|came| came.elapsed() < TOO_SOON);
        let Some(over) = over.filter(|_| !is_too_soon) else { return false };
        if self.tap_side(at, window, cx) {
            return true;
        }
        // At the sides, a second tap would make it a jump.
        if self.may_jump() {
            let wait = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SECOND_TAP).await;
                let _ = this.update(cx, |this, cx| {
                    this.pressed = None;
                    this.press_over(over, cx);
                });
            });
            self.pressed = Some(Pressed { over, _wait: wait });
        } else {
            self.press_over(over, cx);
        }
        true
    }

    fn press_over(&mut self, over: Over, cx: &mut Context<Self>) {
        match over {
            Over::Teaser => self.open_cards(cx),
            Over::HideEndScreen => self.hide_end_screen(cx),
            Over::EndCard(index) => self.open_end_card(index, cx),
        }
    }

    // The video can end right after a tap on a card, and what the person chose goes before what would come next.
    pub(super) fn opens_end_card(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(Pressed { over: over @ Over::EndCard(_), .. }) = self.pressed.take() else { return false };
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.press_over(over, cx));
        });
        true
    }

    // In the settings of a video that has any of it.
    pub(super) fn over_video_entry(&self, cx: &Context<Self>) -> Option<Entry> {
        if !self.has_end_screen() && !self.has_teasers(cx) {
            return None;
        }
        let is_on = cx.global::<Settings>().on_phone.has_channel_cards;
        let toggle = Self::act(cx, |_, cx| {
            Settings::change(
                |settings| {
                    let shows = &mut settings.on_phone.has_channel_cards;
                    *shows = !*shows;
                },
                cx,
            );
            cx.notify();
        });
        Some(Entry::new(Icon::Overlay, text::player::CARDS_OVER_VIDEO.get(), toggle).set_to(if is_on {
            text::common::ON.get()
        } else {
            text::common::OFF.get()
        }))
    }
}
