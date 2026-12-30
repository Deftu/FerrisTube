use ferristube_backend::Hdr;
use ferristube_gpui_sys::Side;
use gpui::{App, Pixels, Size, Window, px};

use super::strip::STRIP;
use crate::guide::page_width;
use crate::player::hdr_on;
use crate::watch_page::TOP_BAR;

pub const ASPECT: f32 = 9.0 / 16.0;
const MARGIN: f32 = 16.0;
const ABOVE: f32 = 8.0;
// The next Short shows here already.
const BELOW: f32 = 32.0;
// The website puts the player this far left of the middle.
const SHIFT: f32 = 48.0;
const RADIUS: f32 = 12.0;
// Between a Short and the ones above and below it.
const SPACING: f32 = 16.0;
// Between the player and its buttons, and between those and the panel.
pub const GAP: f32 = 4.0;
pub const COLUMN: f32 = 64.0;
// The arrows at the right edge.
pub const ARROW: f32 = 56.0;
pub const ARROW_MARGIN: f32 = 24.0;
const ALL_LABELS_FROM: f32 = 460.0;
const PANEL: f32 = 482.0;
const MIN_PANEL: f32 = 300.0;
// Beside a large player, the panel grows until its lines get too long to read.
pub const WIDEST_PANEL: f32 = 640.0;
const PANEL_SHARE: f32 = 0.8;
const BESIDE_FROM: f32 = 1000.0;
// In a window that is all video.
pub const NARROWEST_BESIDE: f32 = 340.0;
// Of the player, where the panel is a sheet over its lower part.
pub const SHEET: f32 = 0.65;
const WIDEST_SHEET: f32 = 640.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub button: f32,
    pub button_gap: f32,
    // Across the player, in the screen's own pixels.
    pub rows: u32,
    pub hdr: Hdr,
    // Its buttons lie over it then.
    pub is_edge_to_edge: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelStyle {
    // On the page, beside the player.
    Card,
    // Over the lower part of a player that fills the window.
    Sheet,
    // Beside that player, as high as the window.
    Column,
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub top: f32,
    pub frame: Frame,
    pub spacing: f32,
    // Where the player is alone, and where it is with the panel open.
    left: [f32; 2],
    // How many of the pixels that places are rounded to make up one unit.
    grid: f32,
    pub panel: PanelStyle,
    panel_left: f32,
    pub panel_top: f32,
    pub panel_width: f32,
    pub panel_height: f32,
}

impl Frame {
    fn new(width: f32, height: f32, rows: u32) -> Self {
        let is_tall = height >= ALL_LABELS_FROM;
        Self {
            width,
            height,
            radius: 0.0,
            button: if is_tall { 48.0 } else { 40.0 },
            button_gap: if is_tall { 8.0 } else { 4.0 },
            rows,
            hdr: Hdr::default(),
            is_edge_to_edge: false,
        }
    }
}

impl Layout {
    // `bar` is what something else takes from the lower edge of the window, and `widened` where Shorts mode made room
    // for the panel.
    pub fn new(is_in_mode: bool, widened: Option<Side>, bar: f32, window: &Window, cx: &App) -> Self {
        let is_fullscreen = window.is_fullscreen();
        let view = window.viewport_size();
        if is_in_mode && !is_fullscreen {
            let is_rtl = cx.direction().is_rtl();
            // The layout mirrors a page from right to left, but the window has real sides.
            let widened = widened.map(|side| if is_rtl { side.other() } else { side });
            return Self::edge_to_edge(view, widened, window.scale_factor(), hdr_on(window, cx));
        }
        let (width, height, above, below) = if is_fullscreen {
            (f32::from(view.width), f32::from(view.height), 0.0, 0.0)
        } else {
            (page_width(window, cx), f32::from(view.height) - TOP_BAR - bar, ABOVE, BELOW)
        };
        let buttons = GAP + COLUMN;
        let widest = width - buttons - 2.0 * MARGIN;
        let player_width = ((height - above - below) * ASPECT).min(widest).max(1.0).floor();
        let player_height = (player_width / ASPECT).floor();
        let rows = (player_width * window.scale_factor()).round() as u32;
        let radius = if is_fullscreen { 0.0 } else { RADIUS };
        let frame = Frame { radius, hdr: hdr_on(window, cx), ..Frame::new(player_width, player_height, rows) };

        // The arrows go away where the panel needs their room.
        let room = width - 2.0 * MARGIN - player_width - buttons - GAP;
        let panel_beside = (room - ARROW - ARROW_MARGIN).clamp(MIN_PANEL, wanted_panel(player_width));
        let is_beside = view.width >= px(BESIDE_FROM) && room >= panel_beside;
        let alone = ((width - player_width) / 2.0 - SHIFT).min(width - MARGIN - player_width - buttons).max(MARGIN);
        let together = player_width + buttons + GAP + panel_beside;
        let (left, panel_left, panel_width) = if is_beside {
            let free = width - together;
            let left = (free / 2.0).min(free - ARROW - 2.0 * ARROW_MARGIN).max(MARGIN);
            (left, left + player_width + buttons + GAP, panel_beside)
        } else {
            let panel_width = PANEL.min(width - 2.0 * MARGIN).max(player_width);
            (alone, alone.min(width - MARGIN - panel_width).max(MARGIN), panel_width)
        };
        let top = above + ((height - above - below - player_height) / 2.0).floor();
        Self {
            width,
            height,
            top,
            frame,
            spacing: SPACING,
            left: [alone, left],
            grid: 1.0,
            panel: PanelStyle::Card,
            panel_left,
            panel_top: top,
            panel_width,
            panel_height: player_height,
        }
    }

    fn edge_to_edge(view: Size<Pixels>, widened: Option<Side>, scale: f32, hdr: Hdr) -> Self {
        let (width, height) = (f32::from(view.width), (f32::from(view.height) - STRIP).max(1.0));
        let video = (tall_width(width, height) * scale).round() / scale;
        let rows = (video.min(height * ASPECT) * scale).round() as u32;
        let free = width - video;
        let is_beside = free >= NARROWEST_BESIDE;
        let (panel_width, panel_height) = if is_beside {
            // A window that was made wider has all of it for the panel.
            (if free < WIDEST_PANEL + 1.0 { free } else { wanted_panel(video) }, height)
        } else {
            (width.min(WIDEST_SHEET), (height * SHEET).round())
        };
        let edge = (free - panel_width) / 2.0;
        let (left, panel_left) = match widened {
            _ if !is_beside => (free / 2.0, (width - panel_width) / 2.0),
            Some(Side::Left) => (edge + panel_width, edge),
            _ => (edge, edge + video),
        };
        let alone = if widened.is_some() { left } else { free / 2.0 };
        Self {
            width,
            height,
            top: 0.0,
            frame: Frame { is_edge_to_edge: true, hdr, ..Frame::new(video, height, rows) },
            spacing: 0.0,
            left: [alone, left],
            grid: scale,
            panel: if is_beside { PanelStyle::Column } else { PanelStyle::Sheet },
            panel_left,
            panel_top: height - panel_height,
            panel_width,
            panel_height,
        }
    }

    // `opened` goes from 0 to 1 while the panel comes in.
    pub fn left(&self, opened: f32) -> f32 {
        let [alone, with_panel] = self.left;
        self.on_grid(alone + (with_panel - alone) * opened)
    }

    pub fn panel_left(&self) -> f32 {
        self.on_grid(self.panel_left)
    }

    fn on_grid(&self, at: f32) -> f32 {
        (at * self.grid).round() / self.grid
    }

    pub fn has_arrows(&self, is_panel_open: bool) -> bool {
        if self.frame.is_edge_to_edge {
            return false;
        }
        let right = if is_panel_open {
            self.panel_left + self.panel_width
        } else {
            self.left(0.0) + self.frame.width + GAP + COLUMN
        };
        right <= self.width - ARROW - ARROW_MARGIN
    }
}

// How wide a video is that is as high as this, in a window that can have another shape. A pixel more or less comes from
// rounding.
pub fn tall_width(width: f32, height: f32) -> f32 {
    let wanted = height * ASPECT;
    if (width - wanted).abs() < 1.5 { width } else { width.min(wanted) }
}

pub fn wanted_panel(player_width: f32) -> f32 {
    (player_width * PANEL_SHARE).clamp(PANEL, WIDEST_PANEL).floor()
}
