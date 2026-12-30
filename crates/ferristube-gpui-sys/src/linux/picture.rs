use std::sync::Arc;

use ferristube_video_sys::{Buffers, Texture};
use gpui::{VideoBuffer, VideoBuffers, VideoPicture, VideoPlanes};

struct Shown(Arc<Texture>);

impl VideoPlanes for Shown {
    fn luma(&self) -> &[u8] {
        self.0.planes().map_or(&[], |planes| planes.luma())
    }

    fn chroma(&self) -> &[u8] {
        self.0.planes().map_or(&[], |planes| planes.chroma())
    }
}

impl VideoBuffers for Shown {
    fn plane(&self, plane: usize) -> Option<VideoBuffer<'_>> {
        let plane = self.0.buffers()?.plane(plane)?;
        Some(VideoBuffer {
            file: plane.file,
            format: plane.format,
            modifier: plane.modifier,
            offset: plane.offset,
            pitch: plane.pitch,
        })
    }

    fn planes(&self) -> Option<&dyn VideoPlanes> {
        Buffers::refuse();
        self.0.planes().is_some().then_some(self)
    }
}

pub fn picture(texture: &Arc<Texture>) -> VideoPicture {
    let shown = Arc::new(Shown(texture.clone()));
    if texture.buffers().is_some() { VideoPicture::DmaBuf(shown) } else { VideoPicture::Planes(shown) }
}
