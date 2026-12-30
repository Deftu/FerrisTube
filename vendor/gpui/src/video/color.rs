// Written for FerrisTube. See PATCHES.md.
use crate::{VideoFrame, VideoMatrix, VideoTransfer};

const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
// The white of a video that is fitted into SDR, from ITU-R BT.2408.
const SDR_WHITE: f32 = 203.0;
// The screen that HLG's own curve is made for. Brighter ones show it like this one.
const HLG_PEAK: f32 = 1000.0;
const HLG_GAMMA: f32 = 1.2;
const DARKEST_PEAK: f32 = 100.0;

/// How a video's picture is changed before it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoFilter {
    /// 1 changes nothing.
    pub brightness: f32,
    /// 1 changes nothing.
    pub contrast: f32,
    /// 1 changes nothing.
    pub saturation: f32,
    /// 0 changes nothing.
    pub sharpness: f32,
}

impl Default for VideoFilter {
    fn default() -> Self {
        Self {
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            sharpness: 0.0,
        }
    }
}

impl VideoFilter {
    /// What brightness and contrast do to each color together.
    pub fn gain_and_offset(&self) -> (f32, f32) {
        (self.brightness * self.contrast, 0.5 - 0.5 * self.contrast)
    }

    /// Works the colours into the rows of a YCbCr to RGB matrix, so that they cost the shader nothing.
    pub fn apply(&self, rows: [[f32; 4]; 3]) -> [[f32; 4]; 3] {
        let (gain, offset) = self.gain_and_offset();
        let mut rows = rows.map(|row| row.map(|value| value * gain));
        for row in &mut rows {
            row[3] += offset;
        }
        let grey: [f32; 4] = std::array::from_fn(|column| {
            LUMA.iter()
                .zip(&rows)
                .map(|(share, row)| share * row[column])
                .sum()
        });
        rows.map(|row| {
            std::array::from_fn(|column| {
                grey[column] + self.saturation * (row[column] - grey[column])
            })
        })
    }
}

impl VideoFrame {
    /// The rows of the matrix that turns the frame's values into RGB, with the offset last.
    pub fn rgb_rows(&self) -> [[f32; 4]; 3] {
        let (kr, kb) = match self.matrix {
            VideoMatrix::Bt601 => (0.299, 0.114),
            VideoMatrix::Bt709 => (0.2126, 0.0722),
            VideoMatrix::Bt2020 => (0.2627, 0.0593),
        };
        let kg = 1.0 - kr - kb;
        // P010 has its 10 bits at the upper end of 16.
        let (scale, middle) = if self.ten_bit {
            (65535.0 / (1023.0 * 64.0), 512.0 / 1023.0)
        } else {
            (1.0, 128.0 / 255.0)
        };
        let (luma_scale, chroma_scale, black) = match (self.full_range, self.ten_bit) {
            (true, _) => (1.0, 1.0, 0.0),
            (false, false) => (255.0 / 219.0, 255.0 / 224.0, 16.0 / 255.0),
            (false, true) => (1023.0 / 876.0, 1023.0 / 896.0, 64.0 / 1023.0),
        };
        let row = |cb: f32, cr: f32| {
            let (cb, cr) = (cb * chroma_scale, cr * chroma_scale);
            [
                luma_scale * scale,
                cb * scale,
                cr * scale,
                -luma_scale * black - (cb + cr) * middle,
            ]
        };
        [
            row(0.0, 2.0 * (1.0 - kr)),
            row(
                -2.0 * kb * (1.0 - kb) / kg,
                -2.0 * kr * (1.0 - kr) / kg,
            ),
            row(2.0 * (1.0 - kb), 0.0),
        ]
    }
}

/// How bright a display in HDR mode is, in nits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayLight {
    /// The white of everything that isn't HDR.
    pub white: f32,
    /// The brightest that the display can show.
    pub peak: f32,
}

/// What a shader needs to know to turn the values of an HDR video into colors of the window.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
#[allow(missing_docs)]
pub struct HdrParams {
    pub white: f32,
    pub source_peak: f32,
    pub is_hlg: f32,
    pub system_gamma: f32,
    pub source_signal: f32,
    pub target_signal: f32,
    pub knee: f32,
    pub limit: f32,
    pub gain: f32,
    pub offset: f32,
    pub saturation: f32,
    pub has_filter: f32,
}

impl HdrParams {
    /// For a window in SDR if there is no `light`. Nothing if the video isn't HDR.
    pub fn new(
        transfer: VideoTransfer,
        light: Option<DisplayLight>,
        filter: Option<VideoFilter>,
    ) -> Option<Self> {
        let (white, target_peak) =
            light.map_or((SDR_WHITE, SDR_WHITE), |light| (light.white, light.peak));
        let (source_peak, is_hlg) = match transfer {
            VideoTransfer::Sdr => return None,
            VideoTransfer::Pq { peak } => (peak, false),
            // HLG has no brightness of its own. In HDR it's made for the display, so nothing has to be fitted.
            VideoTransfer::Hlg if light.is_some() => {
                (target_peak.clamp(DARKEST_PEAK, HLG_PEAK), true)
            }
            VideoTransfer::Hlg => (HLG_PEAK, true),
        };
        let limit = if light.is_some() { 0.0 } else { 1.0 };
        Some(Self::fitted(white, (source_peak, is_hlg), target_peak, limit, filter))
    }

    /// For a window whose 1 is white and that can be `headroom` times as bright. Without headroom it's the same as in
    /// SDR, so that a display can change its brightness in small steps. Nothing if the video isn't HDR.
    pub fn above_white(
        transfer: VideoTransfer,
        headroom: f32,
        filter: Option<VideoFilter>,
    ) -> Option<Self> {
        let source = match transfer {
            VideoTransfer::Sdr => return None,
            VideoTransfer::Pq { peak } => (peak, false),
            VideoTransfer::Hlg => (HLG_PEAK, true),
        };
        let headroom = headroom.max(1.0);
        let limit = (1.055 * headroom.powf(1.0 / 2.4) - 0.055).max(1.0);
        Some(Self::fitted(SDR_WHITE, source, SDR_WHITE * headroom, limit, filter))
    }

    /// In groups of four, as Metal and WGSL lay them out.
    pub fn rows(&self) -> [[f32; 4]; 3] {
        [
            [self.white, self.source_peak, self.is_hlg, self.system_gamma],
            [self.source_signal, self.target_signal, self.knee, self.limit],
            [self.gain, self.offset, self.saturation, self.has_filter],
        ]
    }

    fn fitted(
        white: f32,
        (source_peak, is_hlg): (f32, bool),
        target_peak: f32,
        limit: f32,
        filter: Option<VideoFilter>,
    ) -> Self {
        let is_fitted = source_peak > target_peak;
        let (source_signal, target_signal) = (pq(source_peak), pq(target_peak));
        let filter = filter.unwrap_or_default();
        let (gain, offset) = filter.gain_and_offset();
        Self {
            white,
            source_peak,
            is_hlg: if is_hlg { 1.0 } else { 0.0 },
            // From ITU-R BT.2390, for displays that aren't as bright as HLG's own.
            system_gamma: HLG_GAMMA * 1.111_f32.powf((source_peak / HLG_PEAK).log2()),
            source_signal,
            target_signal,
            knee: if is_fitted {
                (1.5 * target_signal / source_signal - 0.5).max(0.0)
            } else {
                1.0
            },
            limit,
            gain,
            offset,
            saturation: filter.saturation,
            has_filter: if (gain, offset, filter.saturation) == (1.0, 0.0, 1.0) {
                0.0
            } else {
                1.0
            },
        }
    }
}

fn pq(nits: f32) -> f32 {
    let power = (nits / 10_000.0).clamp(0.0, 1.0).powf(0.159_301_76);
    ((0.835_937_5 + 18.851_563 * power) / (1.0 + 18.6875 * power)).powf(78.84375)
}
