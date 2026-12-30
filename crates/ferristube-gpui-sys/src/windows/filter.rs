use std::sync::{Arc, OnceLock};

use gpui::{Bounds, Corners, Pixels, VideoFilter, VideoFrame, VideoSource, Window};
use gpui_renderer_d3d11::{FilteredVideo, SphereVideo};

use super::sphere::look;
use super::video::{frame, paint_video};
use crate::{Filter, PictureSource};

struct Adapter<S> {
    source: Arc<S>,
    filtered: Arc<FilteredVideo>,
    filter: Filter,
    // Only made for a video that goes all around the person.
    sphere: OnceLock<Arc<SphereVideo>>,
}

impl<S: PictureSource> VideoSource for Adapter<S> {
    fn frame(&self, adapter: i64) -> Option<VideoFrame> {
        let mut picture = self.source.picture(adapter)?;
        let seen = picture.sphere.take();
        let frame = frame(picture);
        if let Some(seen) = seen {
            let sphere = self.sphere.get_or_init(|| Arc::new(SphereVideo::new(self.filter.into())));
            sphere.hold(look(&seen), frame.keepalive);
            return Some(VideoFrame { keepalive: sphere.clone(), ..frame });
        }
        self.filtered.hold(frame.keepalive);
        Some(VideoFrame { keepalive: self.filtered.clone(), ..frame })
    }
}

impl From<Filter> for VideoFilter {
    fn from(filter: Filter) -> Self {
        let Filter { brightness, contrast, saturation, sharpness } = filter;
        Self { brightness, contrast, saturation, sharpness }
    }
}

pub fn paint_filtered_video<S: PictureSource>(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    corner_radii: Corners<Pixels>,
    filter: Filter,
    source: Arc<S>,
) {
    if filter == Filter::default() {
        return paint_video(window, bounds, corner_radii, source);
    }
    let filtered = Arc::new(FilteredVideo::new(filter.into()));
    window.paint_video(bounds, corner_radii, Arc::new(Adapter { source, filtered, filter, sphere: OnceLock::new() }));
}
