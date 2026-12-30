use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use ndk_sys::{
    AHardwareBuffer, AHardwareBuffer_Desc, AHardwareBuffer_Format, AHardwareBuffer_UsageFlags,
    AHardwareBuffer_describe, AIMAGE_FORMATS, AImage, AImage_delete, AImage_getHardwareBuffer, AImageReader,
    AImageReader_ImageListener, AImageReader_acquireLatestImage, AImageReader_delete, AImageReader_getWindow,
    AImageReader_newWithUsage, AImageReader_setImageListener, ANativeWindow, media_status_t,
};
use parking_lot::{Condvar, Mutex};

// Seven that wait for their time, the one on screen, two that the renderer still reads, and the two that Android wants to
// have left for taking the newest one.
const MOST: i32 = 12;
// A decoder writes its picture a moment after it was asked to.
const PATIENCE: Duration = Duration::from_millis(500);
// Decoders bring their own size.
const USUAL_SIZE: (i32, i32) = (1920, 1080);

// Where a decoder puts its pictures.
pub struct Images {
    reader: Arc<Reader>,
}

struct Reader {
    raw: NonNull<AImageReader>,
    arrived: Box<Arrived>,
}

#[derive(Default)]
struct Arrived {
    count: Mutex<u32>,
    changed: Condvar,
}

// SAFETY: image readers can be used from any thread.
unsafe impl Send for Reader {}
// SAFETY: as above, and the count has a lock.
unsafe impl Sync for Reader {}

impl Images {
    pub fn open() -> Result<Self> {
        let usage = AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE.0;
        let format = AIMAGE_FORMATS::AIMAGE_FORMAT_PRIVATE.0 as i32;
        let mut raw = null_mut();
        // SAFETY: the pointer outlives the call.
        let status = unsafe { AImageReader_newWithUsage(USUAL_SIZE.0, USUAL_SIZE.1, format, usage, MOST, &mut raw) };
        check(status).context("making room for the decoder's pictures")?;
        let reader = Reader { raw: NonNull::new(raw).context("no image reader")?, arrived: Box::default() };
        let context: *const Arrived = &raw const *reader.arrived;
        let mut listener =
            AImageReader_ImageListener { context: context.cast_mut().cast(), onImageAvailable: Some(arrive) };
        // SAFETY: the context stays where it is until the reader is deleted, which ends the calls.
        check(unsafe { AImageReader_setImageListener(raw, &mut listener) }).context("listening for pictures")?;
        Ok(Self { reader: Arc::new(reader) })
    }

    // Belongs to the reader.
    pub fn window(&self) -> *mut ANativeWindow {
        let mut window = null_mut();
        // SAFETY: the reader is alive, and the pointer outlives the call.
        unsafe { AImageReader_getWindow(self.reader.raw.as_ptr(), &mut window) };
        window
    }

    // Gives back a picture that came too late for its turn, which would otherwise pass for the next one.
    pub fn clear(&self) {
        let mut count = self.reader.arrived.count.lock();
        if std::mem::take(&mut *count) > 0 {
            drop(count);
            let _ = self.take();
        }
    }

    // Waits for the picture that the decoder was just told to show.
    pub fn next(&self) -> Result<Image> {
        let mut count = self.reader.arrived.count.lock();
        while *count == 0 {
            let waited = self.reader.arrived.changed.wait_for(&mut count, PATIENCE);
            ensure!(!waited.timed_out(), "the decoder's picture didn't arrive");
        }
        *count = 0;
        drop(count);
        self.take()
    }

    fn take(&self) -> Result<Image> {
        let mut raw = null_mut();
        // SAFETY: the reader is alive, and the pointer outlives the call. This waits until the picture is complete.
        check(unsafe { AImageReader_acquireLatestImage(self.reader.raw.as_ptr(), &mut raw) })
            .context("taking the decoder's picture")?;
        let raw = NonNull::new(raw).context("the decoder's picture is gone")?;
        let mut image = Image { raw, buffer: null_mut(), _reader: self.reader.clone() };
        // SAFETY: the image is ours, and its buffer lives as long as it does.
        check(unsafe { AImage_getHardwareBuffer(raw.as_ptr(), &mut image.buffer) }).context("the picture's buffer")?;
        ensure!(!image.buffer.is_null(), "the picture has no buffer");
        Ok(image)
    }
}

unsafe extern "C" fn arrive(context: *mut c_void, _: *mut AImageReader) {
    // SAFETY: it's the reader's own count, which outlives the calls.
    let arrived = unsafe { &*context.cast::<Arrived>() };
    *arrived.count.lock() += 1;
    arrived.changed.notify_all();
}

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: nobody has an image of it any more, because each one keeps the reader.
        unsafe {
            AImageReader_setImageListener(self.raw.as_ptr(), null_mut());
            AImageReader_delete(self.raw.as_ptr());
        }
    }
}

pub struct Image {
    raw: NonNull<AImage>,
    buffer: *mut AHardwareBuffer,
    // Deleting a reader would take its images along.
    _reader: Arc<Reader>,
}

// SAFETY: an image can be used from any thread, and its buffer is only read.
unsafe impl Send for Image {}
// SAFETY: as above.
unsafe impl Sync for Image {}

impl Image {
    pub fn buffer(&self) -> *mut AHardwareBuffer {
        self.buffer
    }

    // Only says so for the common format. Most vendors have one of their own.
    pub fn is_ten_bit(&self) -> bool {
        // SAFETY: all zeros is a valid description, and the buffer is alive.
        let description = unsafe {
            let mut description: AHardwareBuffer_Desc = std::mem::zeroed();
            AHardwareBuffer_describe(self.buffer, &mut description);
            description
        };
        description.format == AHardwareBuffer_Format::AHARDWAREBUFFER_FORMAT_YCbCr_P010.0
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: the image is ours. The decoder gets its buffer back.
        unsafe { AImage_delete(self.raw.as_ptr()) };
    }
}

fn check(status: media_status_t) -> Result<()> {
    ensure!(status.0 == 0, "Android says {}", status.0);
    Ok(())
}
