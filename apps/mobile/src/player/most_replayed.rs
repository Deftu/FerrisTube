use std::rc::Rc;

use ferristube_tidy::Part;
use ferristube_ui::Replays;
use ferristube_ui::motion::{APPEAR, Transition};
use gpui::prelude::*;
use gpui::{Context, canvas, px};

use super::Player;
use super::controls::GRIP;
use crate::tools::hides;

// It ends below the picture and the time that show over the bar while a finger seeks. Guessed.
const TALL: f32 = 22.0;

// The graph of the parts that people watch again and again, over the bar while a finger seeks.
pub struct MostReplayed {
    pub graph: Option<Rc<Replays>>,
    shown: Transition,
}

impl Default for MostReplayed {
    fn default() -> Self {
        Self { graph: None, shown: Transition::at(0.0) }
    }
}

impl MostReplayed {
    // For another video.
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    pub fn value(&self) -> &Transition {
        &self.shown
    }
}

impl Player {
    pub(super) fn show_replays(&mut self, is_shown: bool, cx: &Context<Self>) {
        let to = f32::from(u8::from(is_shown));
        if cx.reduce_motion() {
            self.replays.shown = Transition::at(to);
        } else {
            self.replays.shown.go(to, GRIP, APPEAR);
        }
    }

    // `bottom` is the upper edge of the bar once a finger holds it, so that the graph is only worked out once.
    pub(super) fn render_replays(&self, bottom: f32, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let shown = self.replays.shown.value();
        if shown <= 0.0 || hides(Part::ReplayGraph, cx) {
            return None;
        }
        let (graph, duration) = (self.replays.graph.clone()?, self.duration().max(0.001));
        let graph = canvas(|_, _, _| (), move |bounds, (), window, _| graph.paint(bounds, duration, window));
        Some(graph.absolute().left_0().w_full().bottom(px(bottom)).h(px(TALL)).opacity(shown))
    }
}
