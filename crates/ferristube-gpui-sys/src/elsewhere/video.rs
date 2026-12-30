use std::sync::{Arc, OnceLock};

use ferristube_video_sys::{Colors, Matrix, Transfer};
use gpui::{
    Bounds, Corners, DevicePixels, Pixels, SphereLook, SphereVideo, VideoFilter, VideoFrame, VideoMatrix, VideoSource,
    VideoTransfer, Window, size,
};

use super::sphere::look;
use crate::{Filter, Picture, PictureSource, picture};

struct Adapter<S> {
    source: Arc<S>,
    filter: Option<VideoFilter>,
    // Only made for a video that goes all around the person.
    sphere: OnceLock<Arc<SphereVideo>>,
}

impl<S> Adapter<S> {
    fn new(source: Arc<S>, filter: Option<VideoFilter>) -> Arc<Self> {
        Arc::new(Self { source, filter, sphere: OnceLock::new() })
    }
}

impl<S: PictureSource> VideoSource for Adapter<S> {
    fn frame(&self, adapter: i64) -> Option<VideoFrame> {
        let (frame, look) = frame(&*self.source, adapter, self.filter)?;
        let Some(look) = look else { return Some(frame) };
        let sphere = self.sphere.get_or_init(Arc::default);
        sphere.hold(look, frame.keepalive);
        Some(VideoFrame { keepalive: sphere.clone(), ..frame })
    }
}

// What `source` shows now, and how a person looks into it if it goes all around them.
pub fn frame(
    source: &impl PictureSource,
    adapter: i64,
    filter: Option<VideoFilter>,
) -> Option<(VideoFrame, Option<SphereLook>)> {
    let Picture { texture, colors, sphere } = source.picture(adapter)?;
    let Colors { matrix, transfer, is_full_range } = colors;
    let frame = VideoFrame {
        picture: picture(&texture),
        filter,
        id: texture.id,
        size: size(DevicePixels(texture.width as i32), DevicePixels(texture.height as i32)),
        matrix: match matrix {
            Matrix::Bt601 => VideoMatrix::Bt601,
            Matrix::Bt709 => VideoMatrix::Bt709,
            Matrix::Bt2020 => VideoMatrix::Bt2020,
        },
        transfer: match transfer {
            Transfer::Sdr => VideoTransfer::Sdr,
            Transfer::Pq { peak } => VideoTransfer::Pq { peak },
            Transfer::Hlg => VideoTransfer::Hlg,
        },
        full_range: is_full_range,
        ten_bit: texture.is_ten_bit,
        keepalive: texture,
    };
    Some((frame, sphere.as_ref().map(look)))
}

// Nothing if the picture stays as it is.
pub fn changes(filter: Filter) -> Option<VideoFilter> {
    let Filter { brightness, contrast, saturation, sharpness } = filter;
    (filter != Filter::default()).then_some(VideoFilter { brightness, contrast, saturation, sharpness })
}

pub fn paint_video<S: PictureSource>(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    corner_radii: Corners<Pixels>,
    source: Arc<S>,
) {
    window.paint_video(bounds, corner_radii, Adapter::new(source, None));
}

pub fn paint_filtered_video<S: PictureSource>(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    corner_radii: Corners<Pixels>,
    filter: Filter,
    source: Arc<S>,
) {
    window.paint_video(bounds, corner_radii, Adapter::new(source, changes(filter)));
}

pub fn request_present(window: &Window) {
    window.request_present();
}
