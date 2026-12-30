// Written for FerrisTube. See PATCHES.md.
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{Receiver, TryRecvError},
    },
};

use wgpu::{SurfaceColorSpace, SurfaceColorSpaces, SurfaceConfiguration, TextureFormat};

use crate::wgpu_renderer::WgpuPipelines;

/// Colors of a window in HDR. They have sRGB's curve like everything else, but go on above white and below black, so
/// that everything blends as in SDR.
pub(crate) const HDR_FORMAT: TextureFormat = TextureFormat::Rgba16Float;
const HDR_COLORS: SurfaceColorSpace = SurfaceColorSpace::ExtendedSrgb;

// The bits of an `f32`, or 0 if the display can't show HDR.
static HEADROOM: AtomicU32 = AtomicU32::new(0);

/// How many times as bright as white the display gets right now. Nothing if it can't show HDR.
pub fn display_headroom() -> Option<f32> {
    match HEADROOM.load(Ordering::Relaxed) {
        0 => None,
        bits => Some(f32::from_bits(bits)),
    }
}

/// Tells the renderer about the display, from any thread. The next frame follows it.
pub fn set_display_headroom(headroom: Option<f32>) {
    let bits = headroom.map_or(0, |headroom| headroom.max(1.0).to_bits());
    HEADROOM.store(bits, Ordering::Relaxed);
}

/// A window's way into HDR and back.
#[derive(Default)]
pub(crate) struct HdrOutput {
    /// Whether the driver has a surface for it, once somebody asked.
    pub(crate) is_possible: Cell<Option<bool>>,
    /// Another thread makes them, because it takes longer than a frame.
    pub(crate) pipelines: Option<Receiver<WgpuPipelines>>,
    // What the surface has in SDR, while it's in HDR.
    usual: Option<(TextureFormat, SurfaceColorSpace)>,
    /// Whether the surface has shown a frame since it's in HDR.
    pub(crate) has_shown: bool,
}

pub(crate) enum Made {
    Ready(WgpuPipelines),
    NotYet,
    Failed,
}

impl HdrOutput {
    pub(crate) fn is_offered(capabilities: &wgpu::SurfaceCapabilities) -> bool {
        capabilities.color_spaces(HDR_FORMAT).contains(SurfaceColorSpaces::EXTENDED_SRGB)
    }

    pub(crate) fn is_on(&self) -> bool {
        self.usual.is_some()
    }

    pub(crate) fn take_made(&mut self, start: impl FnOnce() -> Receiver<WgpuPipelines>) -> Made {
        let made = self.pipelines.get_or_insert_with(start).try_recv();
        match made {
            Ok(pipelines) => {
                self.pipelines = None;
                Made::Ready(pipelines)
            }
            Err(TryRecvError::Empty) => Made::NotYet,
            Err(TryRecvError::Disconnected) => {
                self.pipelines = None;
                Made::Failed
            }
        }
    }

    pub(crate) fn turn_on(&mut self, config: &mut SurfaceConfiguration) {
        self.usual = Some((config.format, config.color_space));
        self.has_shown = false;
        (config.format, config.color_space) = (HDR_FORMAT, HDR_COLORS);
    }

    pub(crate) fn turn_off(&mut self, config: &mut SurfaceConfiguration) {
        if let Some(usual) = self.usual.take() {
            (config.format, config.color_space) = usual;
        }
    }

    pub(crate) fn give_up(&mut self) {
        self.is_possible.set(Some(false));
        set_display_headroom(None);
    }
}
