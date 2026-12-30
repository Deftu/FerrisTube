use std::sync::Arc;

use gpui::{Bounds, Corners, Pixels, VideoFilter, VideoFrame, VideoSource, Window, point, size};
use gpui_platform_apple::{GlowLook, VideoGlow};

use crate::elsewhere::{changes, frame};
use crate::{Filter, Glow, PictureSource};

struct Adapter<S> {
    source: Arc<S>,
    filter: Option<VideoFilter>,
    glow: Arc<VideoGlow>,
    aspect: f32,
}

impl<S: PictureSource> VideoSource for Adapter<S> {
    fn frame(&self, adapter: i64) -> Option<VideoFrame> {
        let (frame, sphere) = frame(&*self.source, adapter, self.filter)?;
        if let Some(look) = sphere {
            self.glow.look_into(look, self.aspect);
        }
        self.glow.hold(frame.keepalive);
        Some(VideoFrame { keepalive: self.glow.clone(), ..frame })
    }
}

// Paints the light around the picture that `source` has at `picture`, and also behind it. `aspect` is the one of the
// video, which the place can miss a little, or the one of the place if the video fills it.
pub fn paint_glow<S: PictureSource>(
    window: &mut Window,
    picture: Bounds<Pixels>,
    aspect: f32,
    glow: &Glow,
    filter: Filter,
    source: Arc<S>,
) {
    if picture.size.width <= Pixels::ZERO || picture.size.height <= Pixels::ZERO || glow.opacity <= 0.0 {
        return;
    }
    let look = look(glow, aspect);
    let margin = size(picture.size.width * (look.margin() / aspect), picture.size.height * look.margin());
    let bounds = Bounds::from_corners(
        point(picture.left() - margin.width, picture.top() - margin.height),
        point(picture.right() + margin.width, picture.bottom() + margin.height),
    );
    let glow = Arc::new(VideoGlow::new(look, glow.opacity));
    window.paint_video(bounds, Corners::default(), Arc::new(Adapter { source, filter: changes(filter), glow, aspect }));
}

// The numbers mean the same as in Ambient light for YouTube.
fn look(glow: &Glow, aspect: f32) -> GlowLook {
    let half_longer_side = aspect.max(1.0) / 2.0;
    let reach = glow.spread * half_longer_side;
    GlowLook {
        reach,
        edge: glow.edge * half_longer_side,
        fade_start: glow.fade_start * reach,
        fade_power: 0.25 / glow.fade_curve.max(0.01),
        blur: 0.25 * glow.blur,
        brightness: glow.brightness,
        contrast: glow.contrast,
        saturation: glow.saturation,
        fade: glow.fade_time,
        covers_bars: glow.covers_black_bars,
    }
}
