use ferristube_backend::{Quality, Settled, video_track};
use gpui::{Context, SharedString};

use super::short::Short;

impl Short {
    pub(super) fn quality_label(&self) -> SharedString {
        let Some(qualities) = &self.qualities else { return SharedString::default() };
        match &qualities.wanted().choice {
            Some(label) => label.clone().into(),
            None => format!("Auto ({})", qualities.shown.format.label).into(),
        }
    }

    // Nothing is Auto.
    pub(super) fn set_quality(&mut self, choice: Option<String>, cx: &mut Context<Self>) {
        self.settle_quality(cx);
        let manner = self.manner.get();
        let (Some(clip), Some(qualities)) = (&self.clip, &mut self.qualities) else { return };
        let format = qualities.format_of(choice.as_deref(), &clip.player, manner.hdr, manner.rows);
        let Some(quality) = format.and_then(|format| qualities.choose(format, choice)) else { return cx.notify() };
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
            self.say(format!("{failed} didn't load, so the video stays at {kept}."), cx);
        }
    }
}
