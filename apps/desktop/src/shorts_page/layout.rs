use ferristube_backend::Hdr;
use gpui::{App, Pixels, Size, Window, px};

use super::mode::STRIP;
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
const WIDEST_PANEL: f32 = 640.0;
const PANEL_SHARE: f32 = 0.8;
const BESIDE_FROM: f32 = 1000.0;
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

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub top: f32,
    pub frame: Frame,
    pub spacing: f32,
    // Where the player is alone, and where it is with the panel open.
    left: [f32; 2],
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
    // `bar` is what something else takes from the lower edge of the window.
    pub fn new(is_in_mode: bool, bar: f32, window: &Window, cx: &App) -> Self {
        let is_fullscreen = window.is_fullscreen();
        let view = window.viewport_size();
        if is_in_mode && !is_fullscreen {
            return Self::edge_to_edge(view, window.scale_factor(), hdr_on(window, cx));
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
        let wanted = (player_width * PANEL_SHARE).clamp(PANEL, WIDEST_PANEL).floor();
        let panel_beside = (room - ARROW - ARROW_MARGIN).clamp(MIN_PANEL, wanted);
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
            panel_left,
            panel_top: top,
            panel_width,
            panel_height: player_height,
        }
    }

    fn edge_to_edge(view: Size<Pixels>, scale: f32, hdr: Hdr) -> Self {
        let (width, height) = (f32::from(view.width), (f32::from(view.height) - STRIP).max(1.0));
        let rows = (width.min(height * ASPECT) * scale).round() as u32;
        let panel_width = width.min(WIDEST_SHEET);
        let panel_height = (height * SHEET).round();
        Self {
            width,
            height,
            top: 0.0,
            frame: Frame { is_edge_to_edge: true, hdr, ..Frame::new(width, height, rows) },
            spacing: 0.0,
            left: [0.0; 2],
            panel_left: (width - panel_width) / 2.0,
            panel_top: height - panel_height,
            panel_width,
            panel_height,
        }
    }

    // `opened` goes from 0 to 1 while the panel comes in.
    pub fn left(&self, opened: f32) -> f32 {
        let [alone, with_panel] = self.left;
        (alone + (with_panel - alone) * opened).round()
    }

    pub fn panel_left(&self) -> f32 {
        self.panel_left.round()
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
