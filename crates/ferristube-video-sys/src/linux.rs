mod buffers;
mod device;
mod libva;
mod planes;
mod texture;

use std::mem::replace;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, ensure};
use ffmpeg_next::codec::Context as CodecContext;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;

pub use self::buffers::{Buffers, Plane};
use self::device::Device;
pub use self::planes::Planes;
pub use self::texture::Texture;
use crate::HdrCodec;
use crate::software::Shape;
use crate::watch::Looks;

const MAX_FAILURES: u32 = 5;

// Set once the graphics card decodes, but nothing gets its pictures out. The processor does it all from then on.
static KEEPS_ITS_PICTURES: AtomicBool = AtomicBool::new(false);

// The graphics cards that don't decode at all. Each video would ask them again, and wait for the answer.
static WITHOUT_DECODER: Mutex<Vec<Option<i64>>> = Mutex::new(Vec::new());

// Only the window knows which one it draws with.
pub fn usual_adapter() -> Option<i64> {
    None
}

pub struct Gpu {
    // None where the processor has to decode.
    device: Option<Device>,
    // Pictures in memory that nobody shows any more are used again.
    pool: Vec<Arc<Texture>>,
    fetched: Video,
    failures: u32,
}

impl Gpu {
    // `adapter` is the place of the window's graphics card on the PCI bus, and 0 for one without a place.
    pub fn open(adapter: Option<i64>) -> Result<Self> {
        let adapter = adapter.filter(|&adapter| adapter != 0);
        let mut without = WITHOUT_DECODER.lock().unwrap_or_else(PoisonError::into_inner);
        let is_usable = !KEEPS_ITS_PICTURES.load(Ordering::Relaxed) && !without.contains(&adapter);
        let device = is_usable.then(|| Device::open(adapter)).flatten();
        if is_usable && device.is_none() {
            without.push(adapter);
        }
        Ok(Self { device, pool: Vec::new(), fetched: Video::empty(), failures: 0 })
    }

    // Whether there is anything to attach.
    pub fn decodes(&self) -> bool {
        self.device.is_some()
    }

    pub fn attach(&self, decoder: &mut CodecContext) {
        if let Some(device) = &self.device {
            device.attach(decoder);
        }
    }

    pub fn is_hardware_frame(frame: &Video) -> bool {
        matches!(frame.format(), Pixel::VAAPI | Pixel::CUDA)
    }

    // A new one is needed, which then leaves the graphics card out.
    pub fn is_lost(&self) -> bool {
        self.failures >= MAX_FAILURES
    }

    pub fn copy(&mut self, frame: &Video, _: Option<Looks<'_>>) -> Result<Arc<Texture>> {
        ensure!(Self::is_hardware_frame(frame), "not a hardware frame");
        if frame.format() == Pixel::VAAPI && !Buffers::are_refused() {
            match Buffers::of(frame) {
                Ok(buffers) => {
                    self.failures = 0;
                    return Ok(Arc::new(Texture::on_card(buffers)));
                }
                Err(error) => {
                    log::info!("sharing a picture: {error:#}");
                    Buffers::refuse();
                }
            }
        }
        let copied = self.fetch(frame);
        self.failures = if copied.is_ok() { 0 } else { self.failures + 1 };
        if self.is_lost() {
            KEEPS_ITS_PICTURES.store(true, Ordering::Relaxed);
        }
        copied
    }

    fn fetch(&mut self, frame: &Video) -> Result<Arc<Texture>> {
        let mut fetched = replace(&mut self.fetched, Video::empty());
        device::fetch(frame, &mut fetched)?;
        let texture = self.keep(&fetched);
        self.fetched = fetched;
        texture
    }

    pub fn upload(&mut self, frame: &Video, _: &mut Vec<u8>, _: Option<Looks<'_>>) -> Result<Arc<Texture>> {
        self.keep(frame)
    }

    fn keep(&mut self, frame: &Video) -> Result<Arc<Texture>> {
        let shape = Shape::of(frame)?;
        self.pool.retain(|picture| picture.shape() == shape || Arc::strong_count(picture) > 1);
        // Only this one hands them out, so a picture that nobody else has stays free.
        let free = self.pool.iter_mut().position(|picture| Arc::get_mut(picture).is_some());
        let mut texture = free.map_or_else(|| Arc::new(Texture::empty(shape)), |at| self.pool.swap_remove(at));
        Arc::get_mut(&mut texture).context("the picture is in use")?.fill(frame, shape)?;
        self.pool.push(texture.clone());
        Ok(texture)
    }
}

// The window can only show SDR, so HDR videos aren't picked.
#[derive(Clone, Copy, Debug, Default)]
pub struct HdrDecoders;

impl HdrDecoders {
    pub fn find() -> Self {
        Self
    }

    pub fn can_decode(&self, _: HdrCodec, _: u32, _: u32) -> bool {
        false
    }
}
