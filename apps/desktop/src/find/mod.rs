mod bar;
mod cards;
mod marks;
mod reveal;
mod search;
mod target;
mod texts;
mod view;

use gpui::{Context, Pixels, TextSpot, Window};

pub use self::bar::{FindBar, Room};
pub use self::cards::{tell_card, tell_video};
pub use self::target::Target;
pub use self::texts::{Texts, drawn};
use crate::autoscroll::Scroller;

// A page or a part of one that has something to find. Whatever draws a row gives it its spot with `text_spot`, and the
// letters in it are marked by themselves.
pub trait Findable: Sized + 'static {
    // Everything that has loaded, in the order that people read it. What is covered has no texts.
    fn texts(&mut self, texts: &mut Texts, cx: &mut Context<Self>);

    // What the spot scrolls with, from the inside out.
    fn scrollers(&self, spot: TextSpot, cx: &Context<Self>) -> Vec<Scroller>;

    // For a spot that isn't drawn, because it's far away or folded into something. A list that doesn't scroll by itself
    // returns where in the window it begins.
    fn show(&mut self, _: TextSpot, _: &mut Window, _: &mut Context<Self>) -> Option<Pixels> {
        None
    }

    // For a spot that is there, but with the letters cut off or slid out of sight.
    fn unfold(&mut self, _: TextSpot, _: &mut Window, _: &mut Context<Self>) {}

    fn more(&self, _: &Context<Self>) -> More {
        More::Nothing
    }

    // One page of it.
    fn load_next(&mut self, _: &mut Context<Self>) {}
}

// Whether there is more than what has loaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum More {
    #[default]
    Nothing,
    Waiting,
    Loading,
}

impl More {
    pub fn of(has_more: bool, is_loading: bool) -> Self {
        match (is_loading, has_more) {
            (true, _) => Self::Loading,
            (false, true) => Self::Waiting,
            (false, false) => Self::Nothing,
        }
    }

    // For a page with several lists.
    pub fn or(self, other: Self) -> Self {
        Self::of(self == Self::Waiting || other == Self::Waiting, self == Self::Loading || other == Self::Loading)
    }
}
