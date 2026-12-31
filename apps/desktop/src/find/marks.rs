use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_tidy::Needle;
use gpui::{Hsla, SharedString, TextMark, TextMarkColors, TextMarks, TextSpot, transparent_black};

use super::search::Found;
use crate::theme::Theme;

// The place that the person is at, by what it says. Its number changes while more loads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Current {
    pub spot: TextSpot,
    pub text: SharedString,
    // Which of the same texts in the spot.
    pub twin: usize,
    // Which place in the text, and where that begins.
    pub nth: usize,
    pub start: usize,
}

pub struct Marks {
    // Nothing while no word is there.
    needle: Option<Arc<Needle>>,
    found: Rc<Found>,
    current: Option<Current>,
    // How many texts like the current one this frame has had so far.
    twins: Cell<usize>,
    light: Hsla,
}

impl Marks {
    pub fn new(needle: Option<Arc<Needle>>, found: Rc<Found>, current: Option<Current>, theme: &Theme) -> Self {
        Self { needle, found, current, twins: Cell::new(0), light: theme.link.into() }
    }

    // Which place in this text is the current one.
    fn nth_current(&self, spot: TextSpot, text: &str) -> Option<usize> {
        let current = self.current.as_ref().filter(|current| current.spot == spot && &*current.text == text)?;
        let twin = self.twins.replace(self.twins.get() + 1);
        (twin == current.twin).then_some(current.nth)
    }
}

impl TextMarks for Marks {
    fn begin(&self) {
        self.twins.set(0);
    }

    fn find(&self, spot: TextSpot, text: &str, mark: &mut dyn FnMut(Range<usize>, TextMark)) {
        let Some(needle) = &self.needle else { return };
        // Buttons and other small texts aren't told about, and don't count.
        if !needle.is_in(text) || !self.found.has_text(spot, text) {
            return;
        }
        let current = self.nth_current(spot, text);
        for (nth, part) in needle.find_in(text).enumerate() {
            mark(part, if current == Some(nth) { TextMark::Current } else { TextMark::Found });
        }
    }

    fn of_spot(&self, spot: TextSpot) -> Option<TextMark> {
        if self.current.as_ref().is_some_and(|current| current.spot == spot) {
            return Some(TextMark::Current);
        }
        self.found.has_spot(spot).then_some(TextMark::Found)
    }

    fn colors(&self, mark: TextMark) -> TextMarkColors {
        match mark {
            TextMark::Found => TextMarkColors { fill: self.light.opacity(0.28), border: transparent_black() },
            TextMark::Current => TextMarkColors { fill: self.light.opacity(0.55), border: self.light },
        }
    }
}
