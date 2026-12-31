use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, ImageCache, ImageCacheError, ImageCacheItem, ImageSource, RenderImage, Resource, SharedString, SharedUri,
    Window,
};

// GPUI keeps up to 64 MiB of pictures that aren't on screen on the graphics card. Past that it
// would decode them again on the window's thread, so this has to stay below it.
const MAX_PIXELS: usize = 48 << 20;
// Keeps the number of tiny and failed pictures bounded too.
const LEAST_COST: usize = 32 << 10;
// A picture can fail because of the connection.
const RETRY_AFTER: Duration = Duration::from_secs(60);

// `place` is an address on the web, or a file on this computer.
pub fn resource(place: &str) -> Resource {
    if place.starts_with("https://") || place.starts_with("http://") {
        Resource::Uri(SharedUri::from(SharedString::from(place.to_owned())))
    } else {
        Resource::Path(Path::new(place).into())
    }
}

pub fn picture(place: String) -> ImageSource {
    ImageSource::Resource(resource(&place))
}

// Keeps the pictures used last, so a long list doesn't keep every one in memory.
#[derive(Default)]
pub struct RecentImages {
    images: HashMap<Resource, Entry>,
}

struct Entry {
    image: ImageCacheItem,
    last_draw: u64,
    asked: Instant,
}

impl Entry {
    fn has_failed_long_ago(&self) -> bool {
        matches!(self.image.get(), Some(Err(_))) && self.asked.elapsed() > RETRY_AFTER
    }

    // Nothing while it loads. A cached view on screen may be waiting for it.
    fn cost(&self) -> Option<usize> {
        Some(self.image.get()?.map_or(LEAST_COST, |image| {
            let size = image.size(0);
            let pixels = size.width.0 as usize * size.height.0 as usize * image.frame_count();
            (pixels * 4).max(LEAST_COST)
        }))
    }

    // Views that GPUI didn't render again only count as painted.
    fn is_on_screen(&self, window: &Window) -> bool {
        self.last_draw + 1 >= window.draw_count()
            || self.image.get().and_then(Result::ok).is_some_and(|image| window.is_image_painted(&image))
    }
}

impl RecentImages {
    // For when the system is short of memory. Whatever isn't on screen can load again.
    pub fn let_go(&mut self, window: &mut Window, cx: &mut App) {
        let mut gone = Vec::new();
        self.images.retain(|_, entry| {
            let Some(loaded) = entry.image.get().filter(|_| !entry.is_on_screen(window)) else { return true };
            gone.extend(loaded.ok());
            false
        });
        for image in gone {
            cx.drop_image(image, Some(window));
        }
    }

    fn trim(&mut self, window: &mut Window, cx: &mut App) {
        let mut cost: usize = self.images.values().filter_map(Entry::cost).sum();
        if cost <= MAX_PIXELS {
            return;
        }
        let mut unused: Vec<_> = self
            .images
            .iter()
            .filter(|(_, entry)| !entry.is_on_screen(window))
            .filter_map(|(resource, entry)| Some((entry.last_draw, entry.cost()?, resource.clone())))
            .collect();
        unused.sort_unstable_by_key(|(last_draw, ..)| *last_draw);
        for (_, freed, resource) in unused {
            if cost <= MAX_PIXELS {
                return;
            }
            cost -= freed;
            if let Some(Ok(image)) = self.images.remove(&resource).and_then(|entry| entry.image.get()) {
                cx.drop_image(image, Some(window));
            }
        }
    }
}

impl ImageCache for RecentImages {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let last_draw = window.draw_count();
        if let Some(entry) = self.images.get_mut(resource).filter(|entry| !entry.has_failed_long_ago()) {
            entry.last_draw = last_draw;
            return entry.image.use_image(window);
        }
        self.trim(window, cx);
        let image = ImageCacheItem::new(resource, cx);
        let loaded = image.use_image(window);
        self.images.insert(resource.clone(), Entry { image, last_draw, asked: Instant::now() });
        loaded
    }
}
