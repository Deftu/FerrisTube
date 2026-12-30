use std::sync::Arc;

use ferristube_video_sys::Texture;
use gpui::VideoPicture;

pub fn picture(texture: &Arc<Texture>) -> VideoPicture {
    texture.buffer()
}
