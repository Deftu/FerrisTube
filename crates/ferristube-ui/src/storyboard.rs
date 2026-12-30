use std::sync::Arc;

use ferristube_innertube::StoryboardTile;
use gpui::{App, Bounds, Corners, ImageCacheError, ImageCacheItem, Pixels, RenderImage, Window, point, px, size};

use crate::images::resource;

// One of the pictures on a sheet.
#[derive(Clone)]
pub struct Picture {
    sheet: Arc<RenderImage>,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

// The sheets used last.
#[derive(Default)]
pub struct Sheets {
    entries: Vec<Sheet>,
    uses: u64,
}

struct Sheet {
    address: Arc<str>,
    image: ImageCacheItem,
    last_use: u64,
}

impl Sheets {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    // To call before the sheets of a new frame are asked for. `trim` lets go of the others.
    pub fn begin(&mut self) {
        self.uses += 1;
    }

    // Nothing while its sheet loads, and nothing in it if that failed.
    pub fn picture(&mut self, tile: &StoryboardTile, window: &Window, cx: &mut App) -> Option<Option<Picture>> {
        let sheet = self.get(tile.sheet, window, cx)?;
        let StoryboardTile { x, y, width, height, .. } = *tile;
        Some(sheet.ok().map(|sheet| Picture { sheet, x, y, width, height }))
    }

    // Nothing while it loads. The player is drawn again when it's there.
    pub fn get(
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
    pub fn trim(&mut self, max: usize, window: &mut Window, cx: &mut App) {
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
