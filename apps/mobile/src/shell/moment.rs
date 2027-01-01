use ferristube_link::Phase;
use ferristube_ui::text_input::is_typing;
use gpui::{App, Window, px};

use super::Shell;
use crate::pages::Page;

// When something may come up that nobody has asked for.
impl Shell {
    // A paused video counts, but not one that is over.
    pub fn is_watching(&self, cx: &App) -> bool {
        let player = self.player.read(cx);
        let has_video = player.is_there() && (!player.is_whole() || player.is_full() || !player.is_over());
        // Shorts play as soon as they're open.
        has_video || self.visible_shorts(cx).is_some() || self.is_watching_elsewhere(cx)
    }

    fn is_watching_elsewhere(&self, cx: &App) -> bool {
        let there = self.computers.read(cx).elsewhere(false);
        there.is_some_and(|there| !matches!(there.playback.phase, Phase::Ended | Phase::Failed))
    }

    // Also if it shows already. The settings say the same as the card.
    pub fn hides_updates(&self, cx: &App) -> bool {
        let is_at_settings = matches!(self.pages.top(self.tab), Some(Page::Settings(page)) if page.read(cx).is_main());
        (is_at_settings && !self.player.read(cx).is_whole()) || self.is_watching(cx)
    }

    // Whether the person is in the middle of something.
    pub fn is_busy(&self, window: &Window, cx: &App) -> bool {
        let player = self.player.read(cx);
        self.back.is_some()
            || self.sheet.read(cx).is_open()
            || self.install.read(cx).is_open()
            || self.composer.read(cx).is_open()
            || self.has_form(cx)
            || self.viewer.read(cx).is_open()
            || self.queue_view.read(cx).is_open()
            || self.remote.read(cx).is_open()
            || (player.is_whole() && player.watch().read(cx).has_panel())
            || window.keyboard().bottom > px(0.0)
            || is_typing(window)
    }
}
