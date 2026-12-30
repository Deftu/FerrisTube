use gpui::{App, Bounds, Pixels, Point, point, px, size};

use crate::player::layout::Layout;
use crate::player::progress::HEIGHT as PROGRESS;
use crate::player::view::{PlayerView, fit};

const SIDE: f32 = 12.0;
// The page's title and buttons in full screen.
const TITLE: f32 = 56.0;
const TITLE_SHARE: f32 = 1.0 / 3.0;
const QUICK_WIDTH: f32 = 330.0;
const QUICK_HEIGHT: f32 = 48.0;
const QUICK_BOTTOM: f32 = 76.0;
const TEASER: f32 = 400.0;
const CARDS_BUTTON: f32 = 46.0;
const PROMOTION: (f32, f32) = (320.0, 40.0);
const WATERMARK: f32 = 52.0;
const PROMPT: (f32, f32) = (300.0, 48.0);
const PROMPT_BOTTOM: f32 = 20.0;
const HIDE_BUTTON: (f32, f32) = (90.0, 52.0);
const HIDE_BUTTON_FULL: f32 = 112.0;
const HIDE_BUTTON_ROOM: f32 = 40.0;
const STATS: (f32, f32) = (460.0, 330.0);

impl PlayerView {
    // With the preview over the progress bar, which grows with its picture.
    pub(super) fn controls_height(&self, layout: &Layout) -> Pixels {
        let value = self.controls.value();
        let height = (self.row_height(layout) + PROGRESS) * value;
        px(self.clear_preview(height, layout) + self.cover_height())
    }

    // Where the player and the page have something of their own, from the player's corner.
    pub(super) fn obstacles(&self, layout: &Layout, cx: &App) -> Vec<Bounds<Pixels>> {
        let (width, height) = (f32::from(self.area.width), f32::from(self.area.height));
        let mut obstacles = Vec::new();
        let mut add = |x: f32, y: f32, across: f32, down: f32| {
            if across > 0.0 && down > 0.0 {
                obstacles.push(Bounds::new(point(px(x), px(y)), size(px(across), px(down))));
            }
        };
        let title = self.below_title(TITLE);
        add(0.0, 0.0, width * TITLE_SHARE + 2.0 * SIDE, title);
        let quick = self.above_buttons(QUICK_HEIGHT);
        add(width - QUICK_WIDTH, height - QUICK_BOTTOM - quick, QUICK_WIDTH, quick);
        if self.due_teaser(cx).is_some() {
            add(width - TEASER, 0.0, TEASER, CARDS_BUTTON);
        } else if self.has_cards_button(cx) {
            add(width - CARDS_BUTTON, 0.0, CARDS_BUTTON, CARDS_BUTTON * self.controls.value());
        }
        add(width - CARDS_BUTTON, 0.0, CARDS_BUTTON, self.below_corner() * self.extras.value());
        if self.is_promotion_shown() {
            add(0.0, title, PROMOTION.0, PROMOTION.1);
        }
        let bar = layout.bar * self.controls.value();
        if self.is_watermark_due(cx) {
            let lift = self.above_buttons(WATERMARK) + bar;
            add(width - WATERMARK - SIDE, height - WATERMARK - SIDE - lift, WATERMARK + SIDE, WATERMARK);
        }
        if self.prompt().is_some() {
            let lift = layout.bar + PROMPT_BOTTOM + self.above_buttons(QUICK_HEIGHT + PROMPT_BOTTOM);
            add(width - PROMPT.0, height - lift - PROMPT.1, PROMPT.0, PROMPT.1);
        }
        if let Some(pad) = self.pad_place(true) {
            let corner = pad.bottom_right();
            add(0.0, 0.0, f32::from(corner.x), f32::from(corner.y));
        }
        if self.are_stats_open {
            add(0.0, 0.0, STATS.0, STATS.1);
        }
        let due = self.due_end_cards(cx);
        if due != 0 {
            let lowest = HIDE_BUTTON_FULL.max(self.below_corner() + HIDE_BUTTON_ROOM);
            let button = if self.cover.has_title { lowest } else { HIDE_BUTTON.1 };
            add(width - HIDE_BUTTON.0, 0.0, HIDE_BUTTON.0, button);
            let frame = fit(Bounds::new(Point::default(), self.area), 16, 9);
            obstacles.extend(self.end_screen.areas(due, frame));
        }
        obstacles
    }
}
