use gpui::prelude::*;
use gpui::{Div, Hsla, div, px};

use super::parts::shade;
use crate::theme::Theme;

// Deeper replies stay at this level, so they keep room for their text.
pub const MAX_LEVEL: usize = 5;

const LINE: f32 = 1.0;
const RADIUS: f32 = 16.0;
const AVATAR: f32 = 36.0;
const REPLY_AVATAR: f32 = 24.0;
const FIRST_REPLY: f32 = 48.0;
const STEP: f32 = 36.0;
// Between a line and the picture next to it.
const GAP: f32 = 4.0;
const BEFORE_REPLY: f32 = 12.0;

pub fn avatar_left(level: usize) -> f32 {
    level.checked_sub(1).map_or(0.0, |deeper| FIRST_REPLY + STEP * deeper as f32)
}

pub fn avatar_size(level: usize) -> f32 {
    if level == 0 { AVATAR } else { REPLY_AVATAR }
}

pub fn text_left(level: usize, has_pictures: bool) -> f32 {
    avatar_left(level) + if has_pictures { avatar_size(level) + 16.0 } else { 0.0 }
}

// Buttons for replies start where the line to them ends.
pub fn button_left(level: usize) -> f32 {
    avatar_left(level) - BEFORE_REPLY
}

fn line_left(level: usize) -> f32 {
    avatar_left(level) + avatar_size(level) / 2.0
}

// The lines that tie replies to their comment, in one row of a thread.
#[derive(Clone, Copy, Default)]
pub struct Branches {
    // The levels whose line goes on below this row, one bit each.
    pub below: u8,
    // The level this row branches off to, and how far down.
    pub branch: Option<(usize, f32)>,
    // The level of the comment in this row, and where its picture ends.
    pub avatar: Option<(usize, f32)>,
}

impl Branches {
    // Whether the outermost line is in this row.
    pub fn has_first(self) -> bool {
        self.below & 1 != 0 || self.branch.is_some_and(|(level, _)| level == 1)
    }

    pub fn render(self, is_lit: bool, theme: &Theme) -> impl Iterator<Item = Div> {
        let (plain, lit) = (Hsla::from(shade(theme, 0x3f3f3f, 0xe5e5e5)), Hsla::from(theme.text));
        let color = move |level: usize| if level == 0 && is_lit { lit } else { plain };
        let branch = self.branch.map(|(level, height)| {
            let left = line_left(level - 1);
            // Corners are never rounder than half of their box, so the box is larger than the part that shows.
            let curve = div()
                .absolute()
                .left_0()
                .bottom_0()
                .size(px(2.0 * RADIUS + height))
                .border_l_1()
                .border_b_1()
                .rounded_bl(px(RADIUS))
                .border_color(color(level - 1));
            div()
                .absolute()
                .left(px(left))
                .top_0()
                .w(px(button_left(level) - left))
                .h(px(height))
                .overflow_hidden()
                .child(curve)
        });
        let lines = (0..=MAX_LEVEL).filter(move |level| self.below & (1 << level) != 0).map(move |level| {
            let top = self.avatar.filter(|(own, _)| *own == level).map_or(0.0, |(_, bottom)| bottom + GAP);
            div().absolute().left(px(line_left(level))).top(px(top)).bottom_0().w(px(LINE)).bg(color(level))
        });
        branch.into_iter().chain(lines)
    }
}
