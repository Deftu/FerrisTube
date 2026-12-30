// What stays off the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Cover {
    Account,
    Pages,
    // The guide's list of them.
    Subscriptions,
    // Of private and unlisted videos.
    Titles,
    Notifications,
    Typing,
    Related,
}

// The covered ones, one bit each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Covers(u8);

impl Covers {
    pub fn add(&mut self, cover: Cover) {
        self.0 |= cover.bit();
    }

    pub const fn has(self, cover: Cover) -> bool {
        self.0 & cover.bit() != 0
    }
}

impl Cover {
    const fn bit(self) -> u8 {
        1 << self as u8
    }
}
