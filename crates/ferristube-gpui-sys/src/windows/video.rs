use std::sync::{Arc, OnceLock};

use ferristube_video_sys::{Colors, Matrix, Transfer};
use gpui::{Bounds, Corners, DevicePixels, Pixels, VideoFrame, VideoMatrix, VideoSource, VideoTransfer, Window, size};
use gpui_renderer_d3d11::SphereVideo;

use super::sphere::look;
use crate::{Filter, Picture, PictureSource};

struct Adapter<S> {
    source: Arc<S>,
    // Only made for a video that goes all around the person.
    sphere: OnceLock<Arc<SphereVideo>>,
}

impl<S: PictureSource> VideoSource for Adapter<S> {
    fn frame(&self, adapter: i64) -> Option<VideoFrame> {
        let mut picture = self.source.picture(adapter)?;
        let seen = picture.sphere.take();
        let frame = frame(picture);
        let Some(seen) = seen else { return Some(frame) };
        let sphere = self.sphere.get_or_init(|| Arc::new(SphereVideo::new(Filter::default().into())));
        sphere.hold(look(&seen), frame.keepalive);
        Some(VideoFrame { keepalive: sphere.clone(), ..frame })
    }
}

pub fn frame(picture: Picture) -> VideoFrame {
    let texture = picture.texture;
    let Colors { matrix, transfer, is_full_range } = picture.colors;
    VideoFrame {
        handle: texture.handle(),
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
    }
}

pub fn paint_video<S: PictureSource>(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    corner_radii: Corners<Pixels>,
    source: Arc<S>,
) {
    window.paint_video(bounds, corner_radii, Arc::new(Adapter { source, sphere: OnceLock::new() }));
}

pub fn request_present(window: &Window) {
    window.request_present();
}
