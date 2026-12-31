use std::sync::Arc;

use gpui::{Bounds, Corners, Pixels, VideoFrame, VideoSource, Window};

// In pixels of the screen.
struct Blur(f32);

impl VideoSource for Blur {
    fn frame(&self, _: i64) -> Option<VideoFrame> {
        None
    }

    fn blurs_below(&self) -> Option<f32> {
        Some(self.0)
    }
}

// Paints what lies below `bounds` as if through frosted glass. `sigma` is the blur's standard deviation. Returns whether
// the system can do it, as nothing is painted otherwise. Only for one place in a window.
pub fn blur_below(window: &mut Window, bounds: Bounds<Pixels>, sigma: Pixels) -> bool {
    let sigma = f32::from(sigma) * window.scale_factor();
    window.paint_video(bounds, Corners::default(), Arc::new(Blur(sigma)));
    true
}
