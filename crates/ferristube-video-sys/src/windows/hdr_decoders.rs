use std::sync::OnceLock;

use anyhow::Result;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0, D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2, D3D11_VIDEO_DECODER_DESC,
    ID3D11VideoDevice,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_P010;
use windows::core::Interface;

use super::create_device;
use crate::HdrCodec;

static FOUND: OnceLock<HdrDecoders> = OnceLock::new();

// The largest first.
const SIZES: [(u32, u32); 5] = [(7680, 4320), (3840, 2160), (2560, 1440), (1920, 1080), (1280, 720)];

// What the graphics card that draws the windows decodes by itself with 10 bits per colour.
#[derive(Clone, Copy, Debug, Default)]
pub struct HdrDecoders {
    // In pixels.
    vp9: u32,
    av1: u32,
}

impl HdrDecoders {
    // The first call asks the driver, which can take a moment.
    pub fn find() -> Self {
        *FOUND.get_or_init(|| {
            Self::ask().unwrap_or_else(|error| {
                log::warn!("no HDR videos, the graphics card doesn't say what it decodes: {error:#}");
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
        let (device, _) = create_device(None)?;
        let device: ID3D11VideoDevice = device.cast()?;
        let largest = |profile| {
            // SAFETY: the profile outlives both calls, and the description is complete.
            let is_known = unsafe { device.CheckVideoDecoderFormat(&profile, DXGI_FORMAT_P010) };
            if !is_known.is_ok_and(|is_known| is_known.as_bool()) {
                return 0;
            }
            let has_config = |&(width, height): &(u32, u32)| {
                let desc = D3D11_VIDEO_DECODER_DESC {
                    Guid: profile,
                    SampleWidth: width,
                    SampleHeight: height,
                    OutputFormat: DXGI_FORMAT_P010,
                };
                // SAFETY: as above.
                unsafe { device.GetVideoDecoderConfigCount(&desc) }.is_ok_and(|count| count > 0)
            };
            SIZES.into_iter().find(has_config).map_or(0, |(width, height)| width * height)
        };
        Ok(Self {
            vp9: largest(D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2),
            av1: largest(D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0),
        })
    }
}
