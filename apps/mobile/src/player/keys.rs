use gpui::Context;

use super::{Player, Stage};

impl Player {
    // On a keyboard. Returns whether it means something here.
    pub fn press_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.video.is_none() || !matches!(self.stage, Stage::Video) || self.is_precise() {
            return false;
        }
        match key {
            "space" => {
                self.toggle(cx);
                self.show_controls(cx);
            }
            "left" | "right" if self.is_whole() && !self.is_live() => self.jump(key == "right", cx),
            _ => return false,
        }
        cx.notify();
        true
    }
}
