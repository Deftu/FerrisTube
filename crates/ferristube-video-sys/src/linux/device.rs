use std::ffi::{CStr, CString};
use std::fs::{read_dir, read_to_string};
use std::ptr::{null, null_mut};

use anyhow::{Result, ensure};
use ffmpeg_next::codec::Context as CodecContext;
use ffmpeg_next::ffi::{
    AVBufferRef, AVHWDeviceType, AVHWFramesContext, AVPixelFormat, av_buffer_ref, av_buffer_unref,
    av_hwdevice_ctx_create, av_hwframe_transfer_data,
};
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;
use ffmpeg_next::{Dictionary, Error};

use super::libva;

const NVIDIA: &str = "0x10de";
// Beyond what a decoder needs itself: those that wait for their time, those on screen, and those being drawn.
const PICTURES_AHEAD: i32 = 12;

pub struct Device {
    context: *mut AVBufferRef,
    kind: AVHWDeviceType,
}

// SAFETY: FFmpeg's reference counts are atomic, and both kinds of devices can be used from any thread.
unsafe impl Send for Device {}

impl Device {
    // FFmpeg loads the driver's libraries itself, so nothing here is needed to start the app.
    pub fn open(place: Option<i64>) -> Option<Self> {
        let cuda = || Self::create(AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA, None, &Dictionary::new());
        let vaapi = |name: Option<&CStr>| {
            ensure!(libva::is_there(), "no VA-API");
            // Else FFmpeg goes on with X11, whose libraries can be missing just the same.
            let mut options = Dictionary::new();
            options.set("connection_type", "drm");
            Self::create(AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI, name, &options)
        };
        let card = place.map(Card::at);
        let node = card.as_ref().and_then(|card| card.node.as_deref());
        // NVIDIA's own driver has no VA-API, and the free one for the same cards has no CUDA.
        let opened = if card.as_ref().is_some_and(|card| card.is_nvidia) {
            cuda().or_else(|_| vaapi(node))
        } else {
            vaapi(node).or_else(|_| cuda())
        };
        opened.inspect_err(|error| log::info!("the graphics card doesn't decode videos: {error:#}")).ok()
    }

    fn create(kind: AVHWDeviceType, name: Option<&CStr>, options: &Dictionary) -> Result<Self> {
        let mut device = null_mut();
        let name = name.map_or(null(), CStr::as_ptr);
        // SAFETY: the name is null or ends with a zero, the options are only read, and the device is ours if there is one.
        let code = unsafe { av_hwdevice_ctx_create(&raw mut device, kind, name, options.as_mut_ptr(), 0) };
        ensure!(code >= 0 && !device.is_null(), "no device: {}", Error::from(code));
        Ok(Self { context: device, kind })
    }

    pub fn attach(&self, decoder: &mut CodecContext) {
        // SAFETY: the decoder isn't open yet, and owns the new reference.
        unsafe {
            let decoder = decoder.as_mut_ptr();
            (*decoder).hw_device_ctx = av_buffer_ref(self.context);
            // Pictures from CUDA go through memory, and are free again at once.
            if self.kind == AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI {
                (*decoder).extra_hw_frames = PICTURES_AHEAD;
            }
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: decoders and pictures hold their own references.
        unsafe { av_buffer_unref(&raw mut self.context) };
    }
}

struct Card {
    // Where programs reach it without being the desktop.
    node: Option<CString>,
    is_nvidia: bool,
}

impl Card {
    // Domain, bus, device and function, from the upper bits to the lower ones.
    fn at(place: i64) -> Self {
        let (domain, bus, device, function) = (place >> 16, place >> 8 & 0xff, place >> 3 & 0x1f, place & 7);
        let folder = format!("/sys/bus/pci/devices/{domain:04x}:{bus:02x}:{device:02x}.{function}");
        let is_nvidia = read_to_string(format!("{folder}/vendor")).is_ok_and(|vendor| vendor.trim() == NVIDIA);
        let nodes = read_dir(format!("{folder}/drm")).into_iter().flatten().flatten();
        let node = nodes
            .filter_map(|node| node.file_name().into_string().ok())
            .find(|name| name.starts_with("renderD"))
            .and_then(|name| CString::new(format!("/dev/dri/{name}")).ok());
        Self { node, is_nvidia }
    }
}

// How the card stores the pictures of the pool that the frame is from.
pub fn stored_format(frame: &Video) -> Option<Pixel> {
    // SAFETY: a hardware frame refers to the context of its pool, which outlives it.
    let format: AVPixelFormat = unsafe {
        let pool = (*frame.as_ptr()).hw_frames_ctx;
        if pool.is_null() {
            return None;
        }
        (*(*pool).data.cast::<AVHWFramesContext>()).sw_format
    };
    Some(format.into())
}

// Copies a picture from the card into memory. `to` keeps its memory between pictures of the same kind.
pub fn fetch(from: &Video, to: &mut Video) -> Result<()> {
    let is_fitting = (to.width(), to.height()) == (from.width(), from.height())
        && stored_format(from).is_some_and(|format| format == to.format());
    if !is_fitting {
        *to = Video::empty();
    }
    // SAFETY: both frames are alive, and FFmpeg allocates the second one if it's empty.
    let code = unsafe { av_hwframe_transfer_data(to.as_mut_ptr(), from.as_ptr(), 0) };
    ensure!(code >= 0, "copying a picture from the graphics card: {}", Error::from(code));
    Ok(())
}
