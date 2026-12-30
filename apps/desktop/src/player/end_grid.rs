use ferristube_streamer::Cover;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{Context, Div, MouseButton, Pixels, Stateful, div, px};

use super::layout::Layout;
use super::progress::HEIGHT;
use super::view::{PlayerView, Shape};
use crate::card_list::{Sieve, Spot, is_sifted_out};
use crate::extensions::{Extensions, hides};
use crate::streamer::covers;
use crate::theme::black;
use crate::video_tile::{TILE_TEXT, video_tile};

const MAX_VIDEOS: usize = 12;
const LEAST_TILE: f32 = 250.0;
const MOST_TILE: f32 = 450.0;
// Of the width that all of them share.
const TILE: f32 = 0.27;
const GAP: f32 = 16.0;
const PADDING: f32 = 32.0;
const TIGHT_PADDING: f32 = 16.0;
const ASPECT: f32 = 16.0 / 9.0;

struct Grid {
    columns: usize,
    rows: usize,
    tile: f32,
}

impl Grid {
    fn fit(width: f32, height: f32) -> Self {
        let width = width - 2.0 * PADDING;
        let least = (width * TILE).clamp(LEAST_TILE, MOST_TILE);
        let columns = (((width + GAP) / (least + GAP)) as usize).clamp(1, MAX_VIDEOS);
        let tile = (width - GAP * (columns - 1) as f32) / columns as f32;
        let rows = ((height - 2.0 * PADDING + GAP) / (tile / ASPECT + TILE_TEXT + GAP)) as usize;
        let tile = tile.min((height - 2.0 * TIGHT_PADDING - TILE_TEXT) * ASPECT).max(0.0);
        Self { columns, rows: rows.clamp(1, MAX_VIDEOS.div_ceil(columns)), tile }
    }
}

impl PlayerView {
    fn has_end_grid(&self) -> bool {
        let is_over = self.has_reported_end && self.has_ended() && !self.progress.is_dragged();
        is_over && self.shape == Shape::Page && !self.facts.end_videos.is_empty()
    }

    // What to watch next, over a video that has ended.
    pub(super) fn render_end_grid(&self, layout: &Layout, radius: Pixels, cx: &Context<Self>) -> Option<Stateful<Div>> {
        if !self.has_end_grid() || hides(Part::EndVideos, cx) || covers(Cover::Related, cx) {
            return None;
        }
        let bottom = layout.bar + HEIGHT;
        let grid = Grid::fit(layout.width, f32::from(self.area.height) - bottom);
        let mut sieve = Sieve::new(Spot::Related);
        sieve.renew(cx.global::<Extensions>().tidy());
        let videos = self.facts.end_videos.iter().filter(|card| !is_sifted_out(&sieve, card, false));
        let tiles = videos.take(grid.columns * grid.rows).enumerate();
        let tiles: Vec<_> =
            tiles.filter_map(|(index, card)| video_tile(index, card, grid.tile, &self.dark, cx)).collect();
        Some(
            div()
                .id("end-grid")
                .absolute()
                .inset_0()
                .pb(px(bottom))
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius)
                .bg(black(1.0))
                // A click beside a video would reach the player, which starts the video again.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .w(px(grid.columns as f32 * (grid.tile + GAP) - GAP))
                        .flex()
                        .flex_wrap()
                        .gap(px(GAP))
                        .children(tiles),
                ),
        )
    }
}
