use ferristube_ui::captions::Captioned;
use gpui::Context;

use super::view::{PlayerView, Stage};

impl PlayerView {
    // For settings that came from a file while a video is open.
    pub fn follow_settings(&mut self, cx: &mut Context<Self>) {
        self.apply_volume(cx);
        let look = Self::caption_look(cx).clone();
        self.captions.overlay.borrow_mut().set_look(look);
        if matches!(self.stage, Stage::Video) {
            self.start_captions(cx);
            self.grant_captions(cx);
            self.follow_taste(cx);
        }
        cx.notify();
    }
}
