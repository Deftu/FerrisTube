use gpui::{SharedString, TextSpot};

// Of a part that is always laid out as a whole, so that its texts can be read from the last frame.
const DRAWN: u64 = u64::MAX;

pub fn drawn(part: &'static str) -> TextSpot {
    TextSpot { part, row: DRAWN }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub spot: TextSpot,
    pub text: SharedString,
}

impl Told {
    // Most texts are the very same ones as before.
    pub fn is_same(&self, other: &Self) -> bool {
        let is_shared = self.text.as_ptr() == other.text.as_ptr() && self.text.len() == other.text.len();
        self.spot == other.spot && (is_shared || self.text == other.text)
    }
}

// What a page has to find. Both lists keep their room, because this is filled again and again.
#[derive(Default)]
pub struct Texts {
    pub(super) told: Vec<Told>,
    pub(super) drawn: Vec<Told>,
}

impl Texts {
    pub fn add(&mut self, part: &'static str, row: u64, text: &SharedString) {
        self.add_at(TextSpot { part, row }, text);
    }

    pub fn add_at(&mut self, spot: TextSpot, text: &SharedString) {
        if !text.is_empty() {
            self.told.push(Told { spot, text: text.clone() });
        }
    }

    // Everything in the element with the spot `drawn(part)`.
    pub fn add_drawn(&mut self, part: &'static str) {
        self.told.extend(self.drawn.iter().filter(|told| told.spot == drawn(part)).cloned());
    }

    pub(super) fn begin(&mut self) {
        self.told.clear();
        self.drawn.clear();
    }

    pub(super) fn note_drawn(&mut self, spot: TextSpot, text: &SharedString) {
        if spot.row == DRAWN && !text.is_empty() {
            self.drawn.push(Told { spot, text: text.clone() });
        }
    }
}
