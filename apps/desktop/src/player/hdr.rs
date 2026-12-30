use std::cmp::Reverse;
use std::mem::replace;

use ferristube_gpui_sys::shows_hdr;
use ferristube_innertube::{Player, VideoCodec, VideoFormat};
use ferristube_player::{HdrCodec, HdrDecoders};
use gpui::{App, Context, Window};
use tokio::task::spawn_blocking;

use super::view::PlayerView;
use crate::settings::Settings;

// What becomes of a video's qualities in HDR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hdr {
    is_offered: bool,
    // Whether the display shows it, so that Auto picks it.
    is_shown: bool,
}

impl Hdr {
    pub fn on(window: &Window, cx: &App) -> Self {
        let settings = cx.global::<Settings>();
        let is_shown = settings.hdr && shows_hdr(window);
        Self { is_offered: is_shown || (settings.hdr && settings.hdr_everywhere), is_shown }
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
    if player.hdr_videos.is_empty() {
        return;
    }
    let decoders = spawn_blocking(HdrDecoders::find).await.unwrap_or_default();
    player.hdr_videos.retain(|format| {
        let codec = match format.codec {
            VideoCodec::Vp9 => HdrCodec::Vp9,
            VideoCodec::Av1 => HdrCodec::Av1,
            VideoCodec::H264 => return false,
        };
        decoders.can_decode(codec, format.width, format.height)
    });
    player.hdr_videos.dedup_by(|worse, better| worse.label == better.label);
}

impl PlayerView {
    // Whether the display shows the video in HDR right now.
    pub fn shows_hdr(&self) -> bool {
        let is_hdr = self.content.as_ref().is_some_and(|content| content.qualities.shown.format.is_hdr);
        is_hdr && self.hdr.is_shown && !self.is_ad()
    }

    // The window can go to another display while a video plays, and HDR can be switched in Windows.
    pub(super) fn follow_display(&mut self, window: &Window, cx: &mut Context<Self>) {
        let hdr = Hdr::on(window, cx);
        if replace(&mut self.hdr, hdr) != hdr {
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, Self::follow_hdr);
            })
            .detach();
        }
    }

    fn follow_hdr(&mut self, cx: &mut Context<Self>) {
        let hdr = self.hdr;
        let Some(content) = &mut self.content else { return };
        if content.player.hdr_videos.is_empty() {
            return;
        }
        content.qualities.offered = hdr.offered(&content.player);
        let wanted = content.qualities.wanted();
        let is_auto = wanted.choice.is_none();
        if wanted.format.is_hdr && !hdr.is_offered {
            let quality = wanted.format.quality;
            let same = content.player.videos.iter().find(|format| format.quality == quality && !format.is_premium);
            let choice = same.filter(|_| !is_auto).map(|format| format.label.clone());
            self.set_quality(choice, cx);
        } else if is_auto && wanted.format.is_hdr != hdr.is_shown {
            self.set_quality(None, cx);
        }
        self.wake(cx);
    }
}
