use std::mem::replace;

use ferristube_backend::{Quality, Settled, video_track};
use ferristube_innertube::VideoFormat;
use ferristube_text as text;
use gpui::{Context, SharedString};

use super::short::Short;
use crate::connection::Connection;

impl Short {
    pub(super) fn quality_label(&self) -> SharedString {
        let Some(qualities) = &self.qualities else { return SharedString::default() };
        match &qualities.wanted().choice {
            Some(label) => label.clone().into(),
            None => text::player::auto_quality_now(&qualities.shown.format.label).into(),
        }
    }

    pub(super) fn rows(&self) -> u32 {
        let rows = self.manner.get().rows;
        self.limit.map_or(rows, |most| rows.min(most))
    }

    pub(super) fn is_limited(&self) -> bool {
        self.rows() < self.manner.get().rows
    }

    // What the connection allows has changed. Returns whether it has to be loaded again.
    pub(super) fn follow_limit(&mut self, cx: &mut Context<Self>) -> bool {
        let limit = Connection::limit(cx);
        if replace(&mut self.limit, limit) == limit {
            return false;
        }
        let Some(clip) = &self.clip else { return self.unload() };
        self.is_outdated = true;
        let format = self.manner.get().hdr.best(&clip.player, self.rows()).cloned();
        if let Some(format) = format.filter(|_| !self.is_picked) {
            let choice = self.is_limited().then(|| format.label.clone());
            self.switch_to(format, choice, cx);
        }
        false
    }

    // By hand. Nothing is Auto.
    pub(super) fn set_quality(&mut self, choice: Option<String>, cx: &mut Context<Self>) {
        let manner = self.manner.get();
        let (Some(clip), Some(qualities)) = (&self.clip, &self.qualities) else { return };
        let format = qualities.format_of(choice.as_deref(), &clip.player, manner.hdr, manner.rows);
        let Some(format) = format else { return };
        self.is_picked = true;
        self.switch_to(format, choice, cx);
    }

    fn switch_to(&mut self, format: VideoFormat, choice: Option<String>, cx: &mut Context<Self>) {
        self.settle_quality(cx);
        let (Some(clip), Some(qualities)) = (&self.clip, &mut self.qualities) else { return };
        let Some(quality) = qualities.choose(format, choice) else { return cx.notify() };
        let (youtube, found, format) = (self.backend.youtube.clone(), clip.player.clone(), quality.format.clone());
        let load = self.backend.run(async move { video_track(&youtube, None, &found, &format).await });
        let task = cx.spawn(async move |this, cx| {
            let track = load.await;
            let _ = this.update(cx, |this, cx| {
                this.settle_quality(cx);
                let (Some(clip), Some(qualities)) = (&this.clip, &mut this.qualities) else { return };
                let Some((quality, _)) = qualities.requested.take() else { return };
                match track.and_then(|track| clip.set_video(track)) {
                    Ok(()) => qualities.opened = Some(quality),
                    Err(error) => {
                        log::warn!("the quality didn't change: {error:#}");
                        this.on_failed_quality(quality, cx);
                    }
                }
                this.wake(cx);
            });
        });
        qualities.requested = Some((quality, task));
        cx.notify();
    }

    pub(super) fn settle_quality(&mut self, cx: &mut Context<Self>) {
        let (Some(clip), Some(qualities)) = (&self.clip, &mut self.qualities) else { return };
        match qualities.settle(clip.playback()) {
            Settled::No { has_new_picture: false } => {}
            Settled::No { has_new_picture: true } | Settled::Yes => cx.notify(),
            Settled::Failed(quality) => {
                self.on_failed_quality(quality, cx);
                cx.notify();
            }
        }
    }

    fn on_failed_quality(&mut self, quality: Quality, cx: &mut Context<Self>) {
        let Some(qualities) = &mut self.qualities else { return };
        let failed = quality.format.label;
        let kept = qualities.wanted().format.label.clone();
        let is_missed = quality.choice.is_some() && qualities.requested.is_none();
        qualities.failed.push(failed.clone());
        if is_missed {
            let text = text::player::quality_failed(text::player::QualityFailedValues { failed: &failed, kept: &kept });
            self.say(text, cx);
        }
    }
}
