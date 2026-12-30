use std::slice;

use ferristube_video_sys::{Colors, Gpu, Matrix, Transfer};
use ffmpeg_next::codec::Parameters;
use ffmpeg_next::ffi::{
    AVCodecParameters, AVPacketSideDataType,
    AVPacketSideDataType::{AV_PKT_DATA_CONTENT_LIGHT_LEVEL, AV_PKT_DATA_MASTERING_DISPLAY_METADATA},
};
use ffmpeg_next::frame::Video;
use ffmpeg_next::frame::side_data::Type as SideData;
use ffmpeg_next::util::color::{Primaries, Range, Space, TransferCharacteristic};

const SD_HEIGHT: u32 = 576;
// What most HDR videos are made for, in nits.
const USUAL_PEAK: f32 = 1000.0;
// All that PQ can say.
const HIGHEST_PEAK: f32 = 10_000.0;

// What the file itself says about its colors.
pub struct FileColors {
    transfer: TransferCharacteristic,
    space: Space,
    primaries: Primaries,
    range: Range,
    peak: Option<f32>,
}

impl FileColors {
    pub fn new(parameters: &Parameters) -> Self {
        // SAFETY: the parameters are valid, and only read here.
        let raw = unsafe { &*parameters.as_ptr() };
        Self {
            transfer: raw.color_trc.into(),
            space: raw.color_space.into(),
            primaries: raw.color_primaries.into(),
            range: raw.color_range.into(),
            peak: peak(
                side_data(raw, AV_PKT_DATA_CONTENT_LIGHT_LEVEL),
                side_data(raw, AV_PKT_DATA_MASTERING_DISPLAY_METADATA),
            ),
        }
    }

    // VP9 can't say inside of the video that it's HDR, only the file around it does. A phone's decoder never sees that
    // one, and calls the picture an ordinary one.
    pub fn correct(&self, frame: &mut Video) {
        if is_hdr(self.transfer) && Gpu::is_hardware_frame(frame) && !is_hdr(frame.color_transfer_characteristic()) {
            frame.set_color_transfer_characteristic(self.transfer);
            frame.set_color_space(self.space);
            frame.set_color_primaries(self.primaries);
            frame.set_color_range(self.range);
        }
    }

    pub fn of(&self, frame: &Video) -> Colors {
        let transfer = match frame.color_transfer_characteristic() {
            TransferCharacteristic::SMPTE2084 => {
                let light = frame.side_data(SideData::ContentLightLevel);
                let screen = frame.side_data(SideData::MasteringDisplayMetadata);
                let of_frame =
                    peak(light.as_ref().map(|light| light.data()), screen.as_ref().map(|screen| screen.data()));
                Transfer::Pq { peak: of_frame.or(self.peak).unwrap_or(USUAL_PEAK).min(HIGHEST_PEAK) }
            }
            TransferCharacteristic::ARIB_STD_B67 => Transfer::Hlg,
            _ => Transfer::Sdr,
        };
        let matrix = match frame.color_space() {
            Space::BT470BG | Space::SMPTE170M => Matrix::Bt601,
            Space::BT2020NCL | Space::BT2020CL => Matrix::Bt2020,
            Space::Unspecified if transfer.is_hdr() => Matrix::Bt2020,
            Space::Unspecified if frame.height() <= SD_HEIGHT => Matrix::Bt601,
            _ => Matrix::Bt709,
        };
        Colors { matrix, transfer, is_full_range: frame.color_range() == Range::JPEG }
    }
}

fn is_hdr(transfer: TransferCharacteristic) -> bool {
    matches!(transfer, TransferCharacteristic::SMPTE2084 | TransferCharacteristic::ARIB_STD_B67)
}

fn side_data(raw: &AVCodecParameters, wanted: AVPacketSideDataType) -> Option<&[u8]> {
    let count = usize::try_from(raw.nb_coded_side_data).ok().filter(|_| !raw.coded_side_data.is_null())?;
    // SAFETY: FFmpeg keeps that many entries there, for as long as the parameters live.
    let entries = unsafe { slice::from_raw_parts(raw.coded_side_data, count) };
    let entry = entries.iter().find(|entry| entry.type_ == wanted && !entry.data.is_null())?;
    // SAFETY: as above, each entry has this many bytes.
    Some(unsafe { slice::from_raw_parts(entry.data, entry.size) })
}

// The brightest the video gets, or the screen that it was made on.
fn peak(light: Option<&[u8]>, screen: Option<&[u8]>) -> Option<f32> {
    let of_video = light.and_then(|data| number(data, 0));
    let of_screen = || {
        let data = screen?;
        // FFmpeg's `AVMasteringDisplayMetadata`: the highest luminance as a fraction, and whether it's there.
        let (numerator, denominator, has_luminance) = (number(data, 72)?, number(data, 76)?, number(data, 84)?);
        (has_luminance > 0.0 && denominator > 0.0).then_some(numerator / denominator)
    };
    of_video.filter(|&peak| peak > 0.0).or_else(of_screen).filter(|&peak| peak > 0.0)
}

fn number(data: &[u8], at: usize) -> Option<f32> {
    data.get(at..at + 4)?.try_into().ok().map(|bytes| i32::from_ne_bytes(bytes) as f32)
}
