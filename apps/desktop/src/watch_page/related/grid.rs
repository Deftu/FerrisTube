use gpui::prelude::*;
use gpui::{
    AnyElement, AvailableSpace, Bounds, ContentMask, Context, Div, Pixels, Window, canvas, div, point, px, size,
};

use super::{AHEAD, RelatedView};
use crate::card_state::gone_card;
use crate::cards::VIDEO_ASPECT;
use crate::video_tile::{TILE_TEXT, video_tile};

const SIDE: f32 = 24.0;
const GAP: f32 = 16.0;
const TOP: f32 = 12.0;
// Under the text of every tile, besides the gap.
const BELOW_TILE: f32 = 16.0;
const FOUR_COLUMNS_FROM: f32 = 2200.0;

// The same videos side by side, as they come up over a video in full screen.
#[derive(Clone, Copy)]
pub struct Grid {
    columns: usize,
    tile: f32,
    // In the window. Nothing is drawn above it.
    edge: f32,
}

impl Grid {
    pub fn new(width: f32, window: Pixels, edge: f32) -> Self {
        let columns = if window >= px(FOUR_COLUMNS_FROM) { 4 } else { 3 };
        let gaps = GAP * (columns - 1) as f32;
        Self { columns, tile: ((width - 2.0 * SIDE - gaps) / columns as f32).max(1.0), edge: edge + TOP }
    }

    fn row(self) -> f32 {
        self.tile / VIDEO_ASPECT + TILE_TEXT + BELOW_TILE + GAP
    }

    pub fn height(self, count: usize) -> f32 {
        TOP + count.div_ceil(self.columns) as f32 * self.row()
    }
}

impl RelatedView {
    // Only the tiles near the visible part of the window.
    fn place_tiles(
        &mut self,
        grid: Grid,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let dark = &self.dark;
        let visible = window.content_mask().bounds;
        let top = bounds.top() + px(TOP);
        let row_at = |y: Pixels| ((y - top) / px(grid.row())).max(0.0) as usize;
        let first = row_at(px(grid.edge)) * grid.columns;
        let end = ((row_at(visible.bottom() + px(AHEAD)) + 1) * grid.columns).min(self.rows.len());
        let space = size(px(grid.tile), px(grid.tile / VIDEO_ASPECT + TILE_TEXT));
        let mut tiles = Vec::with_capacity(end.saturating_sub(first));
        for index in first..end {
            let Some(card) = self.rows.get(index) else { break };
            let subject = card.subject();
            let gone = subject.state().and_then(|state| state.gone().map(|gone| gone_card(state, &gone, dark, cx)));
            let tile = gone
                .map(|gone| gone.w_full().h(px(grid.tile / VIDEO_ASPECT)).into_any_element())
                .or_else(|| video_tile(index, card, grid.tile, dark, cx).map(IntoElement::into_any_element));
            let Some(mut tile) = tile else { continue };
            let (row, column) = ((index / grid.columns) as f32, (index % grid.columns) as f32);
            let start = px(SIDE + column * (grid.tile + GAP));
            let left = if window.is_rtl() { bounds.size.width - start - px(grid.tile) } else { start };
            let at = point(left, px(TOP + row * grid.row()));
            tile.prepaint_as_root(bounds.origin + at, space.map(AvailableSpace::Definite), window, cx);
            tiles.push(tile);
        }
        tiles
    }

    pub(super) fn render_grid(&self, grid: Grid, cx: &Context<Self>) -> Div {
        let end = self.has_end().then(|| self.render_end(&self.dark, cx));
        let this = cx.entity();
        let mask = move |window: &Window| {
            let visible = window.content_mask().bounds;
            let top = visible.top().max(px(grid.edge));
            Some(ContentMask { bounds: Bounds::from_corners(point(visible.left(), top), visible.bottom_right()) })
        };
        let tiles = canvas(
            move |bounds, window, cx| {
                window.with_content_mask(mask(window), |window| {
                    this.update(cx, |this, cx| this.place_tiles(grid, bounds, window, cx))
                })
            },
            move |_, mut tiles, window, cx| {
                window.with_content_mask(mask(window), |window| {
                    tiles.iter_mut().for_each(|tile| tile.paint(window, cx));
                });
            },
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_color(self.dark.text)
            .child(div().h(px(grid.height(self.rows.len()))).flex_none().child(tiles.size_full()))
            .children(end)
    }
}
