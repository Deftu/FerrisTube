use ferristube_backend::{Quality, Settled, video_track};
use ferristube_innertube::VideoFormat;
use ferristube_text as text;
use gpui::{Context, SharedString};

use super::{Player, PlayerEvent};

impl Player {
    pub(super) fn quality_label(&self) -> SharedString {
        let Some(content) = &self.content else { return SharedString::default() };
        match &content.qualities.wanted().choice {
            Some(label) => label.clone().into(),
            None => text::player::auto_quality_now(&content.qualities.shown.format.label).into(),
        }
    }

    // By hand. Nothing is Auto.
    pub(super) fn set_quality(&mut self, choice: Option<String>, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        let format = content.qualities.format_of(choice.as_deref(), &content.found, self.hdr, self.rows);
        let Some(format) = format else { return };
        self.allowed.picked = Some(choice.clone());
        self.switch_to(format, choice, cx);
    }

    pub(super) fn switch_to(&mut self, format: VideoFormat, choice: Option<String>, cx: &mut Context<Self>) {
        self.settle_quality(cx);
        let Some(content) = &mut self.content else { return };
        let is_changing = content.qualities.requested.is_some() || content.qualities.opened.is_some();
        if self.unseen.is_dropped && !is_changing {
            // It comes back with the picture.
            content.qualities.shown = Quality { format, choice };
        } else if let Some(quality) = content.qualities.choose(format, choice) {
            self.load_quality(quality, cx);
        }
        cx.notify();
    }

    pub(super) fn tick_quality(&mut self, cx: &mut Context<Self>) {
        self.settle_quality(cx);
        if self.follow_sight(cx) {
            return;
        }
        if let Some(content) = &self.content
            && let Some(format) = content.qualities.upgrade(&content.found, self.hdr, self.rows)
        {
            self.load_quality(Quality { format, choice: None }, cx);
        }
    }

    pub(super) fn load_quality(&mut self, quality: Quality, cx: &mut Context<Self>) {
        let Some(content) = &mut self.content else { return };
        let (youtube, found, format) = (self.backend.youtube.clone(), content.found.clone(), quality.format.clone());
        let live = content.live.clone();
        let load = self.backend.run(async move { video_track(&youtube, live.as_ref(), &found, &format).await });
        let task = cx.spawn(async move |this, cx| {
            let track = load.await;
            let _ = this.update(cx, |this, cx| {
                this.settle_quality(cx);
                let Some(content) = &mut this.content else { return };
                let Some((quality, _)) = content.qualities.requested.take() else { return };
                match track.and_then(|track| content.screen.set_video(track)) {
                    Ok(()) => content.qualities.opened = Some(quality),
                    Err(error) => {
                        log::warn!("the quality didn't change: {error:#}");
                        this.on_failed_quality(quality, cx);
                    }
                }
                this.wake(cx);
            });
        });
        content.qualities.requested = Some((quality, task));
    }

    fn settle_quality(&mut self, cx: &mut Context<Self>) {
        let Some(content) = &mut self.content else { return };
        match content.qualities.settle(&content.screen.playback) {
            Settled::No { has_new_picture: false } => {}
            Settled::No { has_new_picture: true } => cx.notify(),
            Settled::Yes => {
                self.unseen.arrive();
                cx.notify();
            }
            Settled::Failed(quality) => {
                self.on_failed_quality(quality, cx);
                cx.notify();
            }
        }
    }

    fn on_failed_quality(&mut self, quality: Quality, cx: &mut Context<Self>) {
        if self.unseen.is_dropped {
            // There is none that could stay instead.
            return self.unseen.fail();
        }
        let Some(content) = &mut self.content else { return };
        let failed = quality.format.label;
        if quality.choice.is_some() && content.qualities.requested.is_none() {
            let kept = &content.qualities.wanted().format.label;
            let text = text::player::quality_failed(text::player::QualityFailedValues { failed: &failed, kept });
            cx.emit(PlayerEvent::Say(text.into()));
        }
        content.qualities.failed.push(failed);
    }
}
