use std::sync::OnceLock;

use anyhow::Result;
use ferristube_android_sys::call_static_ints;

use crate::HdrCodec;

static FOUND: OnceLock<HdrDecoders> = OnceLock::new();

// What the phone's own decoders can do with 10 bits per colour.
#[derive(Clone, Copy, Debug, Default)]
pub struct HdrDecoders {
    // In pixels.
    vp9: u32,
    av1: u32,
}

impl HdrDecoders {
    // The first call goes through all decoders, which can take a moment.
    pub fn find() -> Self {
        *FOUND.get_or_init(|| {
            Self::ask().unwrap_or_else(|error| {
                log::warn!("no HDR videos, Android doesn't say what it decodes: {error:#}");
                Self::default()
            })
        })
    }

    pub fn can_decode(&self, codec: HdrCodec, width: u32, height: u32) -> bool {
        let largest = match codec {
            HdrCodec::Vp9 => self.vp9,
            HdrCodec::Av1 => self.av1,
        };
        largest > 0 && width.saturating_mul(height) <= largest
    }

    fn ask() -> Result<Self> {
        let found = call_static_ints("Decoders", "largestHdr")?;
        let pixels = |at: usize| found.get(at).and_then(|&pixels| u32::try_from(pixels).ok()).unwrap_or(0);
        Ok(Self { vp9: pixels(0), av1: pixels(1) })
    }
}
