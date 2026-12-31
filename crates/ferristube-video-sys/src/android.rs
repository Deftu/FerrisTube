mod hdr_decoders;
mod images;
mod memory;

use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use ffmpeg_next::codec::Context as CodecContext;
use ffmpeg_next::ffi::{
    AVBufferRef, AVFrame, AVHWDeviceContext, AVHWDeviceType, av_buffer_ref, av_buffer_unref, av_hwdevice_ctx_alloc,
    av_hwdevice_ctx_init,
};
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;
use ffmpeg_next::util::color::TransferCharacteristic;
use parking_lot::Mutex;

pub use self::hdr_decoders::HdrDecoders;
use self::images::{Image, Images};
use self::memory::Memory;
use crate::software::{Shape, next_id};
use crate::watch::Looks;

// Set once the renderer can't take what the decoders give. The processor does it all from then on.
static IS_REFUSED: AtomicBool = AtomicBool::new(false);

// Must match FFmpeg's `AVMediaCodecDeviceContext`.
#[repr(C)]
struct MediaCodecDevice {
    surface: *mut std::ffi::c_void,
    native_window: *mut ndk_sys::ANativeWindow,
    create_window: std::ffi::c_int,
}

// FFmpeg is a part of the app's own library here, and needs these.
#[link(name = "dav1d")]
#[link(name = "z")]
#[link(name = "android")]
unsafe extern "C" {
    // In `libavcodec/mediacodec.h`, which has no bindings.
    fn av_mediacodec_release_buffer(buffer: *mut std::ffi::c_void, render: std::ffi::c_int) -> std::ffi::c_int;
}

// There is just one.
pub fn usual_adapter() -> Option<i64> {
    Some(0)
}

// MediaCodec writes each picture into a buffer that the graphics card can read.
pub struct Gpu {
    decoded: Option<Decoded>,
    // Pictures in memory that nobody shows any more are used again.
    pool: Vec<Arc<Texture>>,
}

struct Decoded {
    hardware: *mut AVBufferRef,
    images: Arc<Images>,
}

// SAFETY: one thread owns it, and FFmpeg's reference counts are atomic.
unsafe impl Send for Decoded {}

impl Gpu {
    pub fn open(_: Option<i64>) -> Result<Self> {
        let decoded = if IS_REFUSED.load(Ordering::Relaxed) { None } else { Some(Decoded::open()?) };
        Ok(Self { decoded, pool: Vec::new() })
    }

    // Whether there is anything to attach.
    pub fn decodes(&self) -> bool {
        self.decoded.is_some()
    }

    pub fn attach(&self, decoder: &mut CodecContext) {
        if let Some(decoded) = &self.decoded {
            // SAFETY: the decoder owns the new reference.
            unsafe { (*decoder.as_mut_ptr()).hw_device_ctx = av_buffer_ref(decoded.hardware) };
        }
    }

    pub fn is_hardware_frame(frame: &Video) -> bool {
        frame.format() == Pixel::MEDIACODEC
    }

    // Android takes decoders away from apps in the background. The decoder says so itself then.
    pub fn is_lost(&self) -> bool {
        false
    }

    pub fn copy(&mut self, frame: &Video, _: Option<Looks<'_>>) -> Result<Arc<Texture>> {
        ensure!(Self::is_hardware_frame(frame), "not a hardware frame");
        ensure!(!IS_REFUSED.load(Ordering::Relaxed), "the renderer can't show the decoder's pictures");
        let decoded = self.decoded.as_ref().context("there is no decoder")?;
        decoded.images.clear();
        // SAFETY: a frame of MediaCodec has its buffer in `data[3]`. Releasing one twice does nothing.
        let code = unsafe {
            let raw: *const AVFrame = frame.as_ptr();
            av_mediacodec_release_buffer((*raw).data[3].cast(), 1)
        };
        if code < 0 {
            bail!("the decoder kept its picture: {}", ffmpeg_next::Error::from(code));
        }
        let image = decoded.images.next()?;
        let is_ten_bit = is_hdr(frame) || image.is_ten_bit();
        Ok(Arc::new(Texture {
            id: next_id(),
            width: (frame.width() & !1).max(2),
            height: (frame.height() & !1).max(2),
            is_ten_bit,
            picture: Pixels::Image(image),
            wanted: Mutex::default(),
        }))
    }

    pub fn upload(&mut self, frame: &Video, _: &mut Vec<u8>, _: Option<Looks<'_>>) -> Result<Arc<Texture>> {
        let shape = Shape::of(frame)?;
        self.pool.retain(|picture| picture.shape() == shape || Arc::strong_count(picture) > 1);
        let free = self.pool.iter_mut().position(|picture| Arc::get_mut(picture).is_some());
        let mut texture = free.map_or_else(|| Arc::new(Texture::empty(shape)), |at| self.pool.swap_remove(at));
        let picture = Arc::get_mut(&mut texture).context("the picture is in use")?;
        let Pixels::Memory(memory) = &mut picture.picture else { bail!("the picture isn't in memory") };
        memory.fill(frame, shape)?;
        picture.id = next_id();
        self.pool.push(texture.clone());
        Ok(texture)
    }
}

impl Decoded {
    fn open() -> Result<Self> {
        let images = Arc::new(Images::open()?);
        // SAFETY: a new hardware context is zeroed until it's initialised, and its device is the struct above. FFmpeg
        // takes its own reference to the window for each decoder, and this one goes before the images do.
        let hardware = unsafe {
            let mut hardware = av_hwdevice_ctx_alloc(AVHWDeviceType::AV_HWDEVICE_TYPE_MEDIACODEC);
            ensure!(!hardware.is_null(), "FFmpeg was built without MediaCodec");
            let device = (*(*hardware).data.cast::<AVHWDeviceContext>()).hwctx.cast::<MediaCodecDevice>();
            *device = MediaCodecDevice { surface: null_mut(), native_window: images.window(), create_window: 0 };
            let code = av_hwdevice_ctx_init(hardware);
            if code < 0 {
                av_buffer_unref(&mut hardware);
                bail!("no MediaCodec device: {}", ffmpeg_next::Error::from(code));
            }
            hardware
        };
        Ok(Self { hardware, images })
    }
}

impl Drop for Decoded {
    fn drop(&mut self) {
        // SAFETY: the reference is ours.
        unsafe { av_buffer_unref(&mut self.hardware) };
    }
}

// YouTube has 10 bits only in its HDR videos.
fn is_hdr(frame: &Video) -> bool {
    matches!(
        frame.color_transfer_characteristic(),
        TransferCharacteristic::SMPTE2084 | TransferCharacteristic::ARIB_STD_B67
    )
}

// How long the screen may take to draw a picture that is wanted in memory.
const PATIENCE: Duration = Duration::from_secs(3);

pub struct Texture {
    picture: Pixels,
    // Whoever waits for the samples of a picture on the graphics card.
    wanted: Mutex<Option<Sender<Vec<u8>>>>,
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub is_ten_bit: bool,
}

enum Pixels {
    // From the processor: luma, then chroma, without gaps between the rows.
    Memory(Memory),
    // From MediaCodec, in a layout that only the graphics card knows.
    Image(Image),
}

impl Texture {
    fn empty(shape: Shape) -> Self {
        let Shape { width, height, is_ten_bit } = shape;
        Self {
            picture: Pixels::Memory(Memory::for_shape(shape)),
            wanted: Mutex::default(),
            id: 0,
            width,
            height,
            is_ten_bit,
        }
    }

    fn shape(&self) -> Shape {
        Shape { width: self.width, height: self.height, is_ten_bit: self.is_ten_bit }
    }

    // Luma and chroma, or nothing for a picture on the graphics card.
    pub fn planes(&self) -> Option<(&[u8], &[u8])> {
        match &self.picture {
            Pixels::Memory(memory) => Some(memory.planes()),
            Pixels::Image(_) => None,
        }
    }

    // The `AHardwareBuffer` with the picture, which lives as long as this does.
    pub fn hardware_buffer(&self) -> Option<*mut std::ffi::c_void> {
        match &self.picture {
            Pixels::Memory(_) => None,
            Pixels::Image(image) => Some(image.buffer().cast()),
        }
    }

    // For a renderer that can't show it. Later pictures come from the processor.
    pub fn refuse(&self) {
        IS_REFUSED.store(true, Ordering::Relaxed);
    }

    pub fn is_lost(&self) -> bool {
        false
    }

    // From the graphics card, it comes once the window has drawn the picture again. Never call it on the thread that
    // draws.
    pub fn read_back(&self) -> Result<Vec<u8>> {
        if let Some((luma, chroma)) = self.planes() {
            return Ok([luma, chroma].concat());
        }
        let (sender, receiver) = channel();
        *self.wanted.lock() = Some(sender);
        let samples = receiver.recv_timeout(PATIENCE);
        self.wanted.lock().take();
        samples.context("the graphics card didn't give the picture")
    }

    // For the renderer, which sends the samples there.
    pub fn take_request(&self) -> Option<Sender<Vec<u8>>> {
        self.wanted.lock().take()
    }
}
