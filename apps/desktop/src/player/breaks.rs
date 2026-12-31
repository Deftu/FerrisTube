use ferristube_backend::{AdBreak, Due, load_break};
use ferristube_innertube::PlayState;
use gpui::Context;

use super::consult::permitted;
use super::view::{PlayerView, Stage};

impl PlayerView {
    // Runs for every frame.
    pub(super) fn pass_breaks(&mut self, cx: &mut Context<Self>) {
        if self.breaks.is_empty() || !matches!(self.stage, Stage::Video) || self.progress.is_dragged() {
            return;
        }
        let Some(content) = &self.content else { return };
        let status = content.screen.playback.status();
        if status.error.is_some() {
            return;
        }
        let position = status.position;
        let Due { near, ready } = self.breaks.pass(position, content.player.duration);
        if (near.is_none() && ready.is_none()) || !self.is_playing() {
            return;
        }
        if let Some(index) = near {
            self.ask_for_break(index, position, cx);
        }
        if let Some(index) = ready {
            self.start_break(index, position, cx);
        }
    }

    // Returns true while the end of the video has to wait for its ads.
    pub(super) fn pass_last_break(&mut self, position: f64, cx: &mut Context<Self>) -> bool {
        let Some((index, is_new)) = self.breaks.pass_end() else { return false };
        if is_new {
            cx.notify();
        }
        self.ask_for_break(index, position, cx);
        !self.breaks.is_answered(index) || self.start_break(index, position, cx)
    }

    fn ask_for_break(&mut self, index: usize, position: f64, cx: &mut Context<Self>) {
        let Some(content) = &self.content else { return };
        let Some((request, place)) = self.breaks.ask(index) else { return };
        let (youtube, player) = (self.backend.youtube.clone(), content.player.clone());
        let nonce = content.reports.nonce().to_owned();
        let load =
            self.backend.run(async move { load_break(&youtube, &player, &request, place, position, &nonce).await });
        let load = cx.spawn(async move |this, cx| {
            let ads = match load.await {
                Ok(ads) => Ok(permitted(&this, ads, cx).await),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| {
                this.breaks.receive(index, ads);
                this.wake(cx);
            });
        });
        self.breaks.wait_for(index, load);
    }

    // Returns false if there is nothing to show.
    fn start_break(&mut self, index: usize, position: f64, cx: &mut Context<Self>) -> bool {
        let Some((place, ads)) = self.breaks.take(index) else { return false };
        cx.notify();
        if ads.is_empty() {
            return false;
        }
        self.end_hold(cx);
        self.menu = None;
        self.close_context_menu(cx);
        self.progress.reset();
        let rate = self.rate();
        let Some(content) = &mut self.content else { return false };
        // The time that the ads take doesn't count as watching the video.
        for url in content.reports.update(position, rate, PlayState::Paused) {
            let youtube = self.backend.youtube.clone();
            self.backend.forget(async move { youtube.report(url).await });
        }
        content.screen.playback.pause();
        self.is_held_back = false;
        self.breaks.running = Some(place);
        self.ads = AdBreak::new(ads);
        self.next_ad(cx);
        true
    }
}
