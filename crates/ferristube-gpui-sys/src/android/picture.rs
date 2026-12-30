use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;

use ferristube_video_sys::Texture;
use gpui::{VideoHardwareBuffer, VideoPicture, VideoPlanes};

struct Planes(Arc<Texture>);

impl VideoPlanes for Planes {
    fn luma(&self) -> &[u8] {
        self.0.planes().map_or(&[], |(luma, _)| luma)
    }

    fn chroma(&self) -> &[u8] {
        self.0.planes().map_or(&[], |(_, chroma)| chroma)
    }
}

struct Buffer(Arc<Texture>);

impl VideoHardwareBuffer for Buffer {
    fn buffer(&self) -> Option<NonNull<c_void>> {
        self.0.hardware_buffer().and_then(NonNull::new)
    }

    fn refuse(&self) {
        self.0.refuse();
    }

    fn wanted_samples(&self) -> Option<Box<dyn FnOnce(Vec<u8>) + Send>> {
        let request = self.0.take_request()?;
        Some(Box::new(move |samples| drop(request.send(samples))))
    }
}

pub fn picture(texture: &Arc<Texture>) -> VideoPicture {
    if texture.hardware_buffer().is_some() {
        VideoPicture::HardwareBuffer(Arc::new(Buffer(texture.clone())))
    } else {
        VideoPicture::Planes(Arc::new(Planes(texture.clone())))
    }
}
