use std::cell::RefCell;
use std::mem::take;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_innertube::StoryboardTile;
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Corners, Div, FontWeight, ImageCacheError, ImageCacheItem, Pixels, RenderImage, SharedString,
    Size, Window, canvas, div, point, px, size,
};

use super::controls::clock;
use super::layout::Layout;
use super::progress::HEIGHT;
use super::text_shadow::{AROUND, shadowed};
use super::view::{PlayerView, Shape};
use crate::images::resource;
use crate::theme::white;

// As many as the strip can show, and their neighbours.
const MAX_SHEETS: usize = 6;
const ASPECT: f32 = 16.0 / 9.0;
// Nothing can be recognized in a smaller one.
const LEAST_HEIGHT: f32 = 40.0;
const GAP: f32 = 9.0;
const BORDER: f32 = 1.0;
const RADIUS: f32 = 8.0;
const HINT: f32 = 20.0;
const PILL_SIDE: f32 = 16.0;
const PILL_TOP: f32 = 8.0;
const PILL_GAP: f32 = 8.0;
const PILL_TEXT: f32 = 13.0;
const PILL_LINE: f32 = 15.0;
const PILL: f32 = PILL_LINE + 2.0 * PILL_TOP;
const PILL_WIDTH: f32 = 300.0;
// From the bottom of the progress bar to the time over it. A title and the graph raise it.
const OVER_BAR: f32 = 26.0;
const OVER_BAR_SMALL: f32 = HEIGHT + 8.0;
const FOR_TITLE: f32 = 16.0;
const FOR_GRAPH: f32 = 14.0;
// The time over the strip.
const OVER_STRIP: f32 = 38.0;
// Of the player's height, for two lines of captions.
const CAPTIONS: f32 = 0.16;
// How close to a moment the pointer has to be, in pixels.
const MARKER_REACH: f64 = 5.0;

#[derive(Default)]
pub struct Preview {
    sheets: Sheets,
    // Where the pointer is, or in the middle of the strip.
    pub picture: Option<Picture>,
    pub strip: Rc<RefCell<Vec<Cell>>>,
    pill_width: f32,
    // What an extension says about that time.
    marker: Option<SharedString>,
    is_active: bool,
    // Whether the large one was drawn the last time.
    pub is_large: bool,
}

// One of the pictures on a sheet.
#[derive(Clone)]
pub struct Picture {
    sheet: Arc<RenderImage>,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

// One of the pictures in the strip. Without one, its place stays dark.
pub struct Cell {
    pub time: f64,
    pub picture: Option<Picture>,
}

// The sheets used last.
#[derive(Default)]
struct Sheets {
    entries: Vec<Sheet>,
    uses: u64,
}

struct Sheet {
    address: Arc<str>,
    image: ImageCacheItem,
    last_use: u64,
}

impl Sheets {
    // Nothing while it loads. The player is drawn again when it's there.
    fn get(
        &mut self,
        address: &Arc<str>,
        window: &Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        if let Some(sheet) = self.entries.iter_mut().find(|sheet| sheet.address == *address) {
            sheet.last_use = self.uses;
            return sheet.image.use_image(window);
        }
        let image = ImageCacheItem::new(&resource(address), cx);
        let loaded = image.use_image(window);
        self.entries.push(Sheet { address: address.clone(), image, last_use: self.uses });
        loaded
    }

    // Also stops loading what isn't wanted any more, and lets go of what didn't load.
    fn trim(&mut self, max: usize, window: &mut Window, cx: &mut App) {
        let uses = self.uses;
        self.entries.retain(|sheet| sheet.last_use == uses || matches!(sheet.image.get(), Some(Ok(_))));
        while self.entries.len() > max {
            let oldest = self.entries.iter().enumerate().min_by_key(|(_, sheet)| sheet.last_use);
            let Some((index, _)) = oldest else { return };
            if let Some(Ok(image)) = self.entries.swap_remove(index).image.get() {
                cx.drop_image(image, Some(window));
            }
        }
    }
}

impl Preview {
    fn load(&mut self, tile: &StoryboardTile, window: &Window, cx: &mut App) -> Option<Option<Picture>> {
        // A download can lack one.
        if tile.sheet.is_empty() {
            return Some(None);
        }
        let sheet = self.sheets.get(tile.sheet, window, cx)?;
        let StoryboardTile { x, y, width, height, .. } = *tile;
        Some(sheet.ok().map(|sheet| Picture { sheet, x, y, width, height }))
    }
}

impl Picture {
    pub fn paint(&self, bounds: Bounds<Pixels>, corners: Corners<Pixels>, window: &mut Window) {
        let sheet = self.sheet.size(0);
        // Enlarged, the pixels at the edge would mix with the picture beside it.
        let edge = if bounds.size.width > px(self.width as f32) { 1 } else { 0 };
        let (width, height) = (self.width.saturating_sub(2 * edge), self.height.saturating_sub(2 * edge));
        if width == 0 || height == 0 {
            return;
        }
        let (across, down) = (bounds.size.width / width as f32, bounds.size.height / height as f32);
        let corner = point(across * (self.x + edge) as f32, down * (self.y + edge) as f32);
        let whole = size(across * i32::from(sheet.width) as f32, down * i32::from(sheet.height) as f32);
        let sheet_bounds = Bounds::new(bounds.origin - corner, whole);
        if let Err(error) = window.paint_image(bounds, sheet_bounds, corners, self.sheet.clone(), 0, false) {
            log::debug!("a preview wasn't drawn: {error:#}");
        }
    }
}

impl PlayerView {
    // Sheets only load while they can be seen: the needed one first, and then its neighbours.
    pub(super) fn load_previews(&mut self, layout: &Layout, window: &mut Window, cx: &mut Context<Self>) {
        let time = self.previewed_time();
        if let Some(time) = time {
            let span = self.span();
            let reach = MARKER_REACH * (span.end - span.start) / f64::from(layout.width.max(1.0));
            self.preview.marker = self.marker_at(time, reach, cx);
            self.preview.pill_width = self.measure_pill(time, window);
        }
        let time = time.filter(|_| !self.is_pip());
        let player = self.content.as_ref().map(|content| content.player.clone());
        let (Some(time), Some(player)) = (time, &player) else {
            if take(&mut self.preview.is_active) || (player.is_none() && !self.preview.sheets.entries.is_empty()) {
                self.preview.picture = None;
                self.preview.strip.borrow_mut().clear();
                self.preview.sheets.uses += 1;
                self.preview.sheets.trim(if player.is_some() { MAX_SHEETS } else { 0 }, window, cx);
            }
            return;
        };
        let Some(storyboard) = &player.storyboard else { return };
        let is_fine = self.progress.has_strip();
        let width = match self.preview_size(layout) {
            _ if is_fine => u32::MAX,
            Some(size) => (size.width * window.scale_factor()).ceil() as u32,
            None => return,
        };
        let Some(tile) = storyboard.tile(time, width) else { return };
        self.preview.is_active = true;
        self.preview.sheets.uses += 1;
        let loaded = self.preview.load(&tile, window, cx);
        let is_settled = loaded.is_some();
        self.preview.picture = loaded.flatten();
        let middle = self.status().map(|status| self.shown_position(&status)).filter(|_| is_fine);
        if let Some((middle, scale)) = middle.zip(self.fine_scale()) {
            let strip = self.preview.strip.clone();
            let mut strip = strip.borrow_mut();
            strip.clear();
            for time in scale.times(middle, layout.width).take_while(|&time| time < player.duration) {
                let tile = storyboard.tile(time, width);
                let picture = tile.and_then(|tile| self.preview.load(&tile, window, cx)).flatten();
                strip.push(Cell { time, picture });
            }
        }
        if is_settled {
            for address in storyboard.neighbours(time, width).into_iter().flatten().filter(|sheet| !sheet.is_empty()) {
                self.preview.sheets.get(address, window, cx);
            }
        }
        self.preview.sheets.trim(MAX_SHEETS, window, cx);
    }

    // What the time is of: a segment, what an extension marks, and the most replayed part or a chapter.
    fn titles_at(&self, position: f64) -> impl Iterator<Item = SharedString> {
        let segment = self.segments.name_at(position).map(SharedString::from);
        let chapter = || self.facts.chapter_at(position).map(|chapter| chapter.title.clone());
        let title = self.replayed_label(position).or_else(chapter).filter(|title| !title.is_empty());
        segment.into_iter().chain(self.preview.marker.clone()).chain(title)
    }

    // It hugs its text, also at the ends of the bar.
    fn measure_pill(&self, position: f64, window: &Window) -> f32 {
        let measure = |text: SharedString| {
            let mut run = window.text_style().to_run(text.len());
            run.font.weight = FontWeight::MEDIUM;
            let size = px(PILL_TEXT);
            f32::from(window.text_system().shape_line(text, size, &[run], None).width).ceil()
        };
        let titles: f32 = self.titles_at(position).map(|title| measure(title) + PILL_GAP).sum();
        (measure(clock(position).into()) + titles + 2.0 * PILL_SIDE + 1.0).min(PILL_WIDTH)
    }

    fn replayed_label(&self, position: f64) -> Option<SharedString> {
        self.facts.replays.as_ref().filter(|_| self.has_graph())?.label_at(position)
    }

    pub(super) fn has_graph(&self) -> bool {
        self.shape == Shape::Page && self.facts.replays.is_some() && !self.hides_graph
    }

    fn pill_bottom(&self) -> f32 {
        if self.is_small() {
            return OVER_BAR_SMALL;
        }
        let title = if self.facts.chapters.is_empty() { 0.0 } else { FOR_TITLE };
        let graph = if self.has_graph() { FOR_GRAPH } else { 0.0 };
        OVER_BAR + title + graph
    }

    // Of the picture over the progress bar. Nothing if there is none, or no room for it.
    fn preview_size(&self, layout: &Layout) -> Option<Size<f32>> {
        if self.is_pip() {
            return None;
        }
        let tile = self.content.as_ref()?.player.storyboard.as_ref()?.tile(0.0, 0)?;
        let aspect = tile.width as f32 / tile.height as f32;
        let player_height = f32::from(self.area.height);
        let captions = if self.captions.is_on && !self.is_small() { player_height * CAPTIONS } else { 0.0 };
        let hint = if self.is_small() { 0.0 } else { HINT };
        let taken = self.row_height(layout) + self.pill_bottom() + PILL + hint + captions + 2.0 * GAP;
        let height = (layout.preview / aspect.max(ASPECT)).min(player_height - taken);
        (height >= LEAST_HEIGHT).then(|| size(height * aspect, height))
    }

    // How far something at the bottom has to be raised to stay clear of the preview.
    pub(super) fn clear_preview(&self, lift: f32, layout: &Layout) -> f32 {
        let raise = self.progress.raise.value();
        if raise == 0.0 {
            return lift;
        }
        let over_bar = if self.progress.is_pointed_at() {
            let hint = if self.is_small() { 0.0 } else { HINT };
            let picture = self.preview_size(layout).map_or(0.0, |size| size.height + GAP + hint);
            self.pill_bottom() + PILL + GAP + picture
        } else {
            OVER_STRIP
        };
        lift + (self.row_height(layout) + over_bar - lift).max(0.0) * raise
    }

    pub(super) fn render_preview(&self, position: f64, at: f32, width: f32, layout: &Layout) -> Div {
        let left = |own: f32| px((at * width - own / 2.0).min(width - own).max(0.0));
        let picture = self.preview.picture.clone().zip(self.preview_size(layout));
        let hint = picture.as_ref().filter(|_| self.fine_scale().is_some()).map(|(_, size)| {
            let text = || {
                div()
                    .flex()
                    .justify_center()
                    .items_center()
                    .gap_1()
                    .text_size(px(12.0))
                    .line_height(px(PILL_LINE))
                    .whitespace_nowrap()
                    .child("Pull up for precise seeking")
            };
            div().ml(left(size.width)).w(px(size.width)).mb(px(5.0 - GAP)).child(shadowed(AROUND, 0.5, text))
        });
        let picture = picture.map(|(picture, size)| {
            let inner = Corners::all(px(RADIUS - BORDER));
            div()
                .flex_none()
                .ml(left(size.width))
                .w(px(size.width))
                .h(px(size.height))
                .p(px(BORDER))
                .rounded(px(RADIUS))
                .bg(white(1.0))
                .child(
                    canvas(|_, _, _| (), move |bounds, (), window, _| picture.paint(bounds, inner, window)).size_full(),
                )
        });
        let titles = self.titles_at(position).map(|title| div().ml(px(PILL_GAP)).truncate().child(title));
        div()
            .absolute()
            .bottom(px(self.pill_bottom()))
            .left_0()
            .w_full()
            .opacity(self.progress.growth.value())
            .flex()
            .flex_col()
            .items_start()
            .gap(px(GAP))
            .children(hint)
            .children(picture)
            .child(
                div()
                    .ml(left(self.preview.pill_width))
                    .w(px(self.preview.pill_width))
                    .h(px(PILL))
                    .px(px(PILL_SIDE))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(self.backdrop(0.6))
                    .text_color(white(1.0))
                    .text_size(px(PILL_TEXT))
                    .line_height(px(PILL_LINE))
                    .font_weight(FontWeight::MEDIUM)
                    .child(div().flex_none().child(clock(position)))
                    .children(titles.collect::<Vec<_>>()),
            )
    }
}
