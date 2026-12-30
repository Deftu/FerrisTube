use std::mem::replace;

use ferristube_backend::Hdr;
use ferristube_gpui_sys::shows_hdr;
use gpui::{App, Context, Window};

use super::view::PlayerView;
use crate::settings::Settings;

pub fn hdr_on(window: &Window, cx: &App) -> Hdr {
    let settings = cx.global::<Settings>();
    let is_shown = settings.hdr && shows_hdr(window);
    Hdr::new(is_shown || (settings.hdr && settings.hdr_everywhere), is_shown)
}

impl PlayerView {
    // Whether the display shows the video in HDR right now.
    pub fn shows_hdr(&self) -> bool {
        let is_hdr = self.content.as_ref().is_some_and(|content| content.qualities.shown.format.is_hdr);
        is_hdr && self.hdr.is_shown() && !self.is_ad()
    }

    // The window can go to another display while a video plays, and HDR can be switched in Windows.
    pub(super) fn follow_display(&mut self, window: &Window, cx: &mut Context<Self>) {
        let hdr = hdr_on(window, cx);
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
        if wanted.format.is_hdr && !hdr.is_offered() {
            let quality = wanted.format.quality;
            let same = content.player.videos.iter().find(|format| format.quality == quality && !format.is_premium);
            let choice = same.filter(|_| !is_auto).map(|format| format.label.clone());
            self.set_quality(choice, cx);
        } else if is_auto && wanted.format.is_hdr != hdr.is_shown() {
            self.set_quality(None, cx);
        }
        self.wake(cx);
    }
}
