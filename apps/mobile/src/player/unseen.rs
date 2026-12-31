use std::sync::Arc;
use std::time::{Duration, Instant};

use ferristube_backend::{Quality, renewed_video};
use gpui::Context;

use super::Player;

// Whoever only looks away for a moment finds the picture still there.
const PATIENCE: Duration = Duration::from_secs(3);
const LONGEST_PAUSE: Duration = Duration::from_secs(30);

// While nobody can see the picture, only the sound loads.
#[derive(Default)]
pub struct Unseen {
    // Since when nobody can.
    since: Option<Instant>,
    // The playback has no video any more, or not yet again.
    pub is_dropped: bool,
    failures: u32,
    next_try: Option<Instant>,
}

impl Unseen {
    pub fn look(&mut self, is_visible: bool) {
        self.since = (!is_visible).then(Instant::now);
        self.next_try = None;
    }

    // The connection may be back.
    pub fn try_soon(&mut self) {
        self.next_try = None;
    }

    pub fn arrive(&mut self) {
        *self = Self { since: self.since, ..Self::default() };
    }

    // The first time, the address may just be too old, which a new one solves at once.
    pub fn fail(&mut self) {
        let pause = Duration::from_secs(1 << self.failures.min(5)).min(LONGEST_PAUSE);
        self.next_try = (self.failures > 0).then(|| Instant::now() + pause);
        self.failures += 1;
    }
}

impl Player {
    // Returns whether the playback is without a video, for which another quality makes no sense.
    pub(super) fn follow_sight(&mut self, cx: &mut Context<Self>) -> bool {
        if self.is_visible {
            if self.unseen.is_dropped && !self.is_broken() {
                self.bring_picture_back(cx);
            }
        } else if self.unseen.since.is_some_and(|since| since.elapsed() >= PATIENCE) {
            self.drop_picture();
        }
        self.unseen.is_dropped
    }

    // A download costs nothing to load, and a live stream has to stay close to its edge.
    fn drop_picture(&mut self) {
        if !self.is_playing() {
            return;
        }
        let Some(content) = self.content.as_mut().filter(|it| it.live.is_none() && it.saved.is_none()) else { return };
        let requested = content.qualities.requested.take().map(|(quality, _)| quality);
        let opened = content.qualities.opened.take();
        let coming = requested.or(opened);
        if self.unseen.is_dropped && coming.is_none() {
            return;
        }
        if let Some(quality) = coming {
            content.qualities.shown = quality;
        }
        content.screen.playback.drop_video();
        self.unseen.is_dropped = true;
    }

    fn bring_picture_back(&mut self, cx: &mut Context<Self>) {
        let Some(content) = &mut self.content else { return };
        let is_coming = content.qualities.requested.is_some() || content.qualities.opened.is_some();
        if is_coming || self.unseen.next_try.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let shown = &content.qualities.shown;
        let quality = Quality { format: shown.format.clone(), choice: shown.choice.clone() };
        if self.unseen.failures == 0 {
            return self.load_quality(quality, cx);
        }
        let (youtube, id, format) =
            (self.backend.youtube.clone(), content.found.video_id.clone(), quality.format.clone());
        let load = self.backend.run(async move { renewed_video(&youtube, &id, &format).await });
        let task = cx.spawn(async move |this, cx| {
            let renewed = load.await;
            let _ = this.update(cx, |this, cx| {
                let Some(content) = &mut this.content else { return };
                let Some((quality, _)) = content.qualities.requested.take() else { return };
                let opened = renewed.and_then(|(found, format, track)| {
                    content.screen.set_video(track)?;
                    content.qualities.offered = this.hdr.offered(&found);
                    content.found = Arc::new(found);
                    Ok(format)
                });
                match opened {
                    Ok(format) => content.qualities.opened = Some(Quality { format, ..quality }),
                    Err(error) => {
                        log::warn!("the picture didn't come back: {error:#}");
                        this.unseen.fail();
                    }
                }
                this.wake(cx);
            });
        });
        content.qualities.requested = Some((quality, task));
    }
}
