use gpui::{Context, Pixels, Point, Window, point};

use super::{Player, Stage};

impl Player {
    // Of what is below the video, while that's across its page.
    pub fn middle_of_page(&self, window: &Window) -> Option<Point<Pixels>> {
        let space = self.space(window);
        let video = self.place.whole(space);
        self.is_whole().then(|| point(video.center().x, (video.bottom() + space.size.height) / 2.0))
    }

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
