use std::rc::Rc;

use ferristube_ui::captions::captions_in;
use gpui::prelude::*;
use gpui::{App, Bounds, Context, Pixels, Window, px};

use super::ambient::Place;
use super::layout::Layout;
use super::view::{PlayerView, Shape, Stage};

const ABOVE_CONTROLS: f32 = 14.0;
const ABOVE_MINI_CONTROLS: f32 = 24.0;
// The miniplayer always shows its progress.
const ABOVE_PROGRESS: f32 = 8.0;

impl PlayerView {
    pub(super) fn render_captions(&self, layout: &Layout, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let overlay = self.captions.overlay.clone();
        if !matches!(self.stage, Stage::Video) || overlay.borrow().is_empty() {
            return None;
        }
        let position = self.screen()?.playback.position();
        let (rest, above) = if self.is_small() { (ABOVE_PROGRESS, ABOVE_MINI_CONTROLS) } else { (0.0, ABOVE_CONTROLS) };
        let lift = ((self.row_height(layout) + above) * self.controls.value()).max(rest);
        let lift = px(self.clear_preview(lift, layout));
        let (place, player) = (self.glow.place.clone(), cx.weak_entity());
        let place = move |_: Bounds<Pixels>| {
            let Place { player, picture } = place.get()?;
            // Black bars below the picture have room for the controls.
            Some((picture, (lift - (player.bottom() - picture.bottom())).max(px(0.0))))
        };
        let on_grab = move |window: &mut Window, cx: &mut App| {
            let _ = player.update(cx, |player, cx| {
                player.menu = None;
                window.focus(&player.focus, cx);
                cx.notify();
            });
        };
        let can_drag = self.shape == Shape::Page;
        Some(captions_in(overlay, position, place, can_drag.then(|| Rc::new(on_grab) as _)))
    }
}
