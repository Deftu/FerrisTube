use gpui::Hsla;

use super::view::PlayerView;
use crate::theme::black;

// Highlights in HDR are brighter than the white of the controls, and shine through what is dark enough in SDR.
const IN_HDR: f32 = 0.75;
const WHOLE_VIDEO_IN_HDR: f32 = 0.65;

// Behind something white over a video.
pub fn backdrop(usual: f32, is_over_hdr: bool) -> Hsla {
    black(if is_over_hdr { usual.max(IN_HDR) } else { usual })
}

impl PlayerView {
    pub fn backdrop(&self, usual: f32) -> Hsla {
        backdrop(usual, self.shows_hdr())
    }

    pub(super) fn whole_backdrop(&self, usual: f32) -> Hsla {
        black(if self.shows_hdr() { usual.max(WHOLE_VIDEO_IN_HDR) } else { usual })
    }
}
