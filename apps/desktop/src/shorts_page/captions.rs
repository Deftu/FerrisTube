use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_innertube::Player;
use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Context, Pixels, canvas, px};

use super::layout::SHEET;
use super::short_view::ShortView;
use crate::player::{CaptionKeys, CaptionState, Captioned, Feedback, captions_over};
use crate::settings::Settings;

const ABOVE_ABOUT: f32 = 12.0;
// Room for the progress bar, if there are no words about the Short.
const LOWEST: f32 = 32.0;

impl CaptionKeys for ShortView {
    fn feedback_mut(&mut self) -> &mut Feedback {
        &mut self.feedback
    }
}

impl Captioned for ShortView {
    type Store = Settings;

    fn captions(&self) -> &CaptionState {
        &self.captions
    }

    fn captions_mut(&mut self) -> &mut CaptionState {
        &mut self.captions
    }

    fn captioned(&self) -> Option<(&Arc<Player>, Option<&str>)> {
        Some((&self.clip.as_ref()?.player, self.audio_track()))
    }

    fn shows_captions(&self) -> bool {
        self.is_current && self.clip.is_some()
    }

    fn on_captions(&mut self, cx: &mut Context<Self>) {
        self.wake(cx);
    }
}

impl ShortView {
    // Notes where the words about the Short begin, which the captions stay above.
    pub(super) fn measure_about(top: Rc<Cell<Option<Pixels>>>) -> impl IntoElement {
        canvas(move |bounds, _, _| top.set(Some(bounds.top())), |_, (), _, _| {}).absolute().inset_0()
    }

    pub(super) fn render_captions(&self) -> Option<AnyElement> {
        let clip = self.clip.as_ref().filter(|_| self.shows_captions())?;
        let about_top = self.about_top.clone();
        about_top.set(None);
        let sheet = if self.frame.is_edge_to_edge { self.frame.height * SHEET * self.covered } else { 0.0 };
        let lift = move |picture: Bounds<Pixels>| {
            let about = about_top.get().map_or(px(LOWEST), |top| picture.bottom() - top + px(ABOVE_ABOUT));
            about.max(px(sheet))
        };
        Some(captions_over(self.captions.overlay.clone(), clip.playback().position(), lift).into_any_element())
    }
}
