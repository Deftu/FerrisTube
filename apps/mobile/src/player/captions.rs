use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_innertube::Player as Found;
use ferristube_ui::captions::{CaptionState, CaptionStore, Captioned, Overlay, captions_over};
use gpui::prelude::*;
use gpui::{App, Bounds, Context, Pixels, div, px};

use super::page::picture_in;
use super::{Player, Stage};
use crate::settings::Settings;

// Above the row of controls, and above the bar while there are none.
const ABOVE_CONTROLS: f32 = 64.0;
const ABOVE_BAR: f32 = 6.0;

pub fn caption_state(cx: &App) -> CaptionState {
    let look = cx.global::<Settings>().captions().look.clone();
    let mut state = CaptionState::new(look.clone());
    // In proportion to a video as wide as a phone, nobody could read them.
    state.overlay = Rc::new(RefCell::new(Overlay::small(look)));
    state
}

impl Captioned for Player {
    type Store = Settings;

    fn captions(&self) -> &CaptionState {
        &self.captions
    }

    fn captions_mut(&mut self) -> &mut CaptionState {
        &mut self.captions
    }

    fn captioned(&self) -> Option<(&Arc<Found>, Option<&str>)> {
        Some((&self.content.as_ref()?.found, self.audio_track()))
    }

    fn shows_captions(&self) -> bool {
        matches!(self.stage, Stage::Video) && self.content.is_some()
    }

    fn on_captions(&mut self, cx: &mut Context<Self>) {
        self.wake(cx);
    }
}

impl Player {
    pub(super) fn render_captions(&self, area: Bounds<Pixels>) -> Option<impl IntoElement + use<>> {
        let screen = &self.content.as_ref().filter(|_| self.shows_captions())?.screen;
        if self.captions.overlay.borrow().is_empty() {
            return None;
        }
        let picture = picture_in(area, &screen.playback.stats());
        let lift = ABOVE_BAR + (ABOVE_CONTROLS - ABOVE_BAR) * self.controls.value();
        // Black bars below the picture have room for the controls.
        let lift = (px(lift) - (area.bottom() - picture.bottom())).max(px(0.0));
        let position = screen.playback.position();
        let captions = captions_over(self.captions.overlay.clone(), position, move |_| lift);
        let corner = picture.origin - area.origin;
        let place = div().absolute().left(corner.x).top(corner.y).w(picture.size.width).h(picture.size.height);
        Some(place.child(captions))
    }
}
