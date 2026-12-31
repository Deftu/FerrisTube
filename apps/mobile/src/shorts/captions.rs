use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_innertube::Player as Found;
use ferristube_ui::captions::{CaptionState, Captioned, captions_over};
use gpui::prelude::*;
use gpui::{Bounds, Context, Pixels, canvas, div, px};

use super::buttons::column;
use super::short::Short;
use crate::settings::Settings;

const ABOVE_ABOUT: f32 = 12.0;
// Where there are no words about the Short.
const LOWEST: f32 = 32.0;

impl Captioned for Short {
    type Store = Settings;

    fn captions(&self) -> &CaptionState {
        &self.captions
    }

    fn captions_mut(&mut self) -> &mut CaptionState {
        &mut self.captions
    }

    fn captioned(&self) -> Option<(&Arc<Found>, Option<&str>)> {
        Some((&self.clip.as_ref()?.player, self.audio_track()))
    }

    fn shows_captions(&self) -> bool {
        self.is_current() && self.clip.is_some()
    }

    fn on_captions(&mut self, cx: &mut Context<Self>) {
        self.wake(cx);
    }
}

impl Short {
    // Notes where the words about the Short begin, which the captions stay above.
    pub(super) fn measure_about(top: Rc<Cell<Option<Pixels>>>) -> impl IntoElement {
        canvas(move |bounds, _, _| top.set(Some(bounds.top())), |_, (), _, _| {}).absolute().inset_0()
    }

    // `sheet` is what it covers from below.
    pub(super) fn render_captions(&self, sheet: Pixels) -> Option<impl IntoElement + use<>> {
        let clip = self.clip.as_ref().filter(|_| self.shows_captions())?;
        if self.captions.overlay.borrow().is_empty() {
            return None;
        }
        let about_top = self.about_top.clone();
        about_top.set(None);
        let lift = move |place: Bounds<Pixels>| {
            let about = about_top.get().map_or(px(LOWEST), |top| place.bottom() - top + px(ABOVE_ABOUT));
            if sheet > px(0.0) { sheet + px(ABOVE_ABOUT) } else { about }
        };
        let captions = captions_over(self.captions.overlay.clone(), clip.playback().position(), lift);
        let right = if sheet > px(0.0) { 0.0 } else { column() };
        Some(div().absolute().top_0().left_0().bottom_0().right(px(right)).child(captions))
    }
}
