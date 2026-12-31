use std::cmp::Reverse;

use ferristube_innertube::{Player, VideoCodec, VideoFormat};
use ferristube_player::{GOES_BY_HARDWARE, HdrCodec, HdrDecoders};
use tokio::task::spawn_blocking;

// What becomes of a video's qualities in HDR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hdr {
    is_offered: bool,
    // Whether the display shows it, so that Auto picks it.
    is_shown: bool,
}

impl Hdr {
    pub fn new(is_offered: bool, is_shown: bool) -> Self {
        Self { is_offered, is_shown }
    }

    pub fn is_offered(self) -> bool {
        self.is_offered
    }

    pub fn is_shown(self) -> bool {
        self.is_shown
    }

    // Everything in the menu, the best first.
    pub fn offered(self, player: &Player) -> Vec<VideoFormat> {
        let mut videos = player.videos.clone();
        if self.is_offered && !player.hdr_videos.is_empty() {
            videos.extend_from_slice(&player.hdr_videos);
            videos.sort_by_key(|format| Reverse((format.quality, format.frame_rate, format.is_hdr, format.is_premium)));
        }
        videos
    }

    pub fn best(self, player: &Player, rows: u32) -> Option<&VideoFormat> {
        let regular = VideoFormat::best_for(&player.videos, rows);
        let hdr = if self.is_shown { VideoFormat::best_for(&player.hdr_videos, rows) } else { None };
        hdr.filter(|hdr| regular.is_none_or(|regular| hdr.quality >= regular.quality)).or(regular)
    }
}

// Leaves out what the graphics card can't decode by itself, which is too much work for most processors.
pub async fn keep_playable(player: &mut Player) {
    if player.hdr_videos.is_empty() && !GOES_BY_HARDWARE {
        return;
    }
    let decoders = spawn_blocking(HdrDecoders::find).await.unwrap_or_default();
    let can_decode = |format: &VideoFormat| {
        let codec = match format.codec {
            VideoCodec::Vp9 => HdrCodec::Vp9,
            VideoCodec::Av1 => HdrCodec::Av1,
            VideoCodec::H264 => return !format.is_hdr,
        };
        decoders.can_decode(codec, format.width, format.height)
    };
    player.hdr_videos.retain(can_decode);
    if GOES_BY_HARDWARE {
        player.go_by_hardware(can_decode);
    }
    player.hdr_videos.dedup_by(|worse, better| worse.label == better.label);
}
