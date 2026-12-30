use std::sync::Arc;

use gpui::{Bounds, Corners, DevicePixels, Pixels, Size, VideoFrame, VideoMatrix, VideoSource, VideoTransfer, Window};
use gpui_renderer_d3d11::{LastFrame as Copied, SeeThrough};

use super::on_top::handle;

// A picture of a whole window, which stays on the graphics card.
pub struct LastFrame(Arc<Copied>);

struct Source<T>(Arc<T>);

impl<T: Send + Sync + 'static> VideoSource for Source<T> {
    fn frame(&self, _: i64) -> Option<VideoFrame> {
        Some(VideoFrame {
            handle: 0,
            id: 0,
            size: Size::default(),
            matrix: VideoMatrix::Bt709,
            transfer: VideoTransfer::Sdr,
            full_range: true,
            ten_bit: false,
            keepalive: self.0.clone(),
        })
    }
}

impl LastFrame {
    // It's there after the next frame that the window shows.
    pub fn of_next(window: &Window) -> Option<Self> {
        Some(Self(Copied::of_next_present(handle(window)?.0 as isize)))
    }

    // The next frame goes here instead of on the screen, and can have another size than the window.
    pub fn instead_of_next(window: &Window, size: Size<DevicePixels>) -> Option<Self> {
        let size = [size.width.0.max(1) as u32, size.height.0.max(1) as u32];
        Some(Self(Copied::instead_of_next_present(handle(window)?.0 as isize, size)))
    }

    // The same, but only what is drawn in that frame, without what would be behind it.
    pub fn see_through(window: &Window, size: Size<DevicePixels>) -> Option<Self> {
        let size = [size.width.0.max(1) as u32, size.height.0.max(1) as u32];
        Some(Self(Copied::see_through(handle(window)?.0 as isize, size)))
    }

    // For a frame that is see-through. The hole has a radius, and nothing shows there.
    pub fn paint_over(
        &self,
        window: &mut Window,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        (hole, radius): (Bounds<Pixels>, Pixels),
        opacity: f32,
    ) {
        let scale = window.scale_factor();
        let (hole, hole_radius) = (hole.scale(scale), radius.scale(scale));
        let copy = SeeThrough { frame: self.0.clone(), hole, hole_radius, opacity };
        window.paint_video(bounds, corner_radii, Arc::new(Source(Arc::new(copy))));
    }

    pub fn paint(&self, window: &mut Window, bounds: Bounds<Pixels>, corner_radii: Corners<Pixels>) {
        window.paint_video(bounds, corner_radii, Arc::new(Source(self.0.clone())));
    }
}

impl Drop for LastFrame {
    fn drop(&mut self) {
        self.0.release();
    }
}
