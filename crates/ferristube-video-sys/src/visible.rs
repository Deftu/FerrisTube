use ffmpeg_next::frame::Video;

// The part of a decoded frame that is there to be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visible {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

impl Visible {
    // FFmpeg has already taken off what is cropped on the right and at the bottom. In a picture on the graphics card, it
    // leaves the left and the top to whoever copies it, and only `Gpu::copy` of Windows does that.
    pub fn of(frame: &Video) -> Self {
        let (width, height) = (frame.width(), frame.height());
        if !cfg!(windows) {
            return Self { left: 0, top: 0, width, height };
        }
        // SAFETY: the frame is alive, and these are plain numbers.
        let (left, top) = unsafe { ((*frame.as_ptr()).crop_left, (*frame.as_ptr()).crop_top) };
        let cropped = |crop: usize, side: u32| u32::try_from(crop).ok().filter(|&crop| crop < side).unwrap_or(0);
        let (left, top) = (cropped(left, width), cropped(top, height));
        Self { left, top, width: width - left, height: height - top }
    }
}
