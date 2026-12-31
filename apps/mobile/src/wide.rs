use gpui::prelude::*;
use gpui::{AnyElement, Div, Edges, Pixels, Size, Window, div, px};

use crate::tabs::TABS;
use crate::video_row::ASPECT;

// From Android's guide: a window that has less than this in one direction is a phone's, whichever way it's held.
pub const PHONE: f32 = 600.0;
// Beside a page, with the tabs. All of the following is guessed.
pub const RAIL: f32 = 72.0;
// As wide as a card would like to be, and the space around the cards.
const CARD: f32 = 340.0;
const MOST_CARDS: f32 = 6.0;
const SIDE: f32 = 16.0;
const RADIUS: f32 = 12.0;
// On a phone, videos stand side by side from here on, as wide as this at least. So do rows with small pictures anywhere.
const COLUMN: f32 = 360.0;
// The most for what is read, and for a list of rows.
pub const READ: f32 = 640.0;
pub const ROWS: f32 = 840.0;
// Beside the video.
const PANEL: f32 = 0.34;
const PANELS: (f32, f32) = (320.0, 420.0);
// Of the height, so that something of the page shows below the video.
const TALLEST: f32 = 0.72;

// An unfolded phone, a tablet, or a window as large as that.
pub fn is_large(window: &Window) -> bool {
    let Size { width, height } = window.viewport_size();
    width >= px(PHONE) && height >= px(PHONE)
}

// Beside the page. Only a large window has the tabs there.
pub fn rail(window: &Window) -> Pixels {
    if is_large(window) { px(RAIL) } else { px(0.0) }
}

// Below it, without what the system has there.
pub fn bar(window: &Window) -> Pixels {
    if is_large(window) { px(0.0) } else { px(TABS) }
}

// What a page keeps free for the system and for the tabs beside it.
pub fn page_insets(window: &Window) -> Edges<Pixels> {
    let safe = window.insets().safe_area;
    Edges { left: safe.left + rail(window), ..safe }
}

pub fn page_width(window: &Window) -> f32 {
    let insets = page_insets(window);
    f32::from(window.viewport_size().width - insets.left - insets.right)
}

// On both sides of something that isn't wider than `most` on a large window.
pub fn margin(most: f32, window: &Window) -> Pixels {
    if is_large(window) { px(((page_width(window) - most) / 2.0).max(0.0)) } else { px(0.0) }
}

// How videos stand beside each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub columns: usize,
    pub side: f32,
    pub gap: f32,
    // Of the pictures. Those that go from edge to edge have none.
    pub radius: f32,
}

impl Default for Grid {
    fn default() -> Self {
        Self { columns: 1, side: 0.0, gap: 0.0, radius: 0.0 }
    }
}

impl Grid {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a screen has few columns")]
    pub fn cards(width: f32, is_large: bool) -> Self {
        if !is_large {
            return Self::rows(width);
        }
        let columns = ((width - SIDE) / (CARD + SIDE)).round().clamp(1.0, MOST_CARDS) as usize;
        Self { columns, side: SIDE, gap: SIDE, radius: RADIUS }
    }

    // For what has spaces of its own.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a screen has few columns")]
    pub fn rows(width: f32) -> Self {
        Self { columns: (width / COLUMN).clamp(1.0, 4.0) as usize, ..Self::default() }
    }

    #[expect(clippy::cast_precision_loss, reason = "a screen has few columns")]
    pub fn cell(&self, width: f32) -> f32 {
        let columns = self.columns as f32;
        (width - 2.0 * self.side - self.gap * (columns - 1.0)) / columns
    }

    pub fn is_large(&self) -> bool {
        self.side > 0.0
    }

    // For those beside each other.
    pub fn line(&self) -> Div {
        div().w_full().px(px(self.side)).flex().gap(px(self.gap))
    }
}

// The video's page in two parts: the video with what is said about it, and all others beside them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beside {
    pub video: Pixels,
    pub height: Pixels,
    pub panel: Pixels,
}

impl Beside {
    // `is_wanted` is for a window that's as low as a phone on its side, but isn't one.
    pub fn of(window: &Window, is_wanted: bool) -> Option<Self> {
        let Size { width, height } = window.viewport_size();
        if width <= height || !(is_large(window) || is_wanted && width >= px(PHONE)) {
            return None;
        }
        let safe = window.insets().safe_area;
        let free = width - safe.left - safe.right;
        let panel = (free * PANEL).clamp(px(PANELS.0), px(PANELS.1));
        let video = (free - panel).min((height - safe.top) * TALLEST * ASPECT);
        Some(Self { video, height: video / ASPECT, panel: free - video })
    }
}

// As wide as a post is at most, whose pictures go by that.
pub fn post_width(window: &Window) -> f32 {
    let width = page_width(window);
    if is_large(window) { width.min(READ) } else { width }
}

// A post among cards.
pub fn in_the_middle(post: impl IntoElement, grid: &Grid) -> AnyElement {
    if !grid.is_large() {
        return post.into_any_element();
    }
    div().w_full().flex().justify_center().child(div().w_full().max_w(px(READ)).child(post)).into_any_element()
}
