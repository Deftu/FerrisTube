use crate::covers::Covers;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    pub covers: Covers,
    pub starts_with_broadcasts: bool,
}

// Whether it's on right now, by hand or because a program to stream with is running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mode {
    pub is_on_by_hand: bool,
    // Nothing until someone has looked. It counts as running until then, so that nothing shows for a moment.
    is_broadcasting: Option<bool>,
    // The person turned it off while that program ran.
    is_dismissed: bool,
}

impl Mode {
    pub fn new(is_on_by_hand: bool) -> Self {
        Self { is_on_by_hand, ..Self::default() }
    }

    pub fn is_on(self, choices: Choices) -> bool {
        self.is_on_by_hand || self.is_on_by_itself(choices)
    }

    pub fn is_on_by_itself(self, choices: Choices) -> bool {
        choices.starts_with_broadcasts && !self.is_dismissed && self.is_broadcasting != Some(false)
    }

    pub fn has_looked(self) -> bool {
        self.is_broadcasting.is_some()
    }

    pub fn hear(&mut self, is_broadcasting: bool) {
        // It has started again, or it's over.
        if self.is_broadcasting == Some(false) || !is_broadcasting {
            self.is_dismissed = false;
        }
        self.is_broadcasting = Some(is_broadcasting);
    }

    // Nobody looks any more.
    pub fn forget_broadcasts(&mut self) {
        self.is_broadcasting = None;
        self.is_dismissed = false;
    }

    pub fn set(&mut self, is_on: bool) {
        self.is_on_by_hand = is_on;
        self.is_dismissed = !is_on && self.is_broadcasting != Some(false);
    }
}
