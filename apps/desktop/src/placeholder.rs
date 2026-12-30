use gpui::prelude::*;
use gpui::{Div, div, px, relative};

use crate::cards::{RADIUS, SMALL_RADIUS, VIDEO_ASPECT};
use crate::theme::Theme;

// Between what lies side by side.
const GAP: f32 = 16.0;
const AVATAR: f32 = 36.0;
const BAR_RADIUS: f32 = 4.0;

// Grey shapes with the places and sizes of what a page is about to show, so that nothing moves once it's there. They
// stand still: nothing has to be drawn while a page loads.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GridOf {
    Videos,
    // Without the pictures of channels.
    PlainVideos,
    Shorts,
}

pub struct GridShape {
    pub of: GridOf,
    pub columns: usize,
    pub card: f32,
    // Below each line of cards.
    pub line_gap: f32,
    // As many lines as fit in here, and the one that this cuts off.
    pub height: f32,
}

// A line of text: `line` is what it takes, `bar` what shows of it, `share` how long it is.
pub fn bar(share: f32, bar: f32, line: f32, theme: &Theme) -> Div {
    let shape = div().w(relative(share)).h(px(bar)).rounded(px(BAR_RADIUS)).bg(theme.chip);
    div().w_full().flex_none().h(px(line)).flex().items_center().child(shape)
}

pub fn block(width: f32, height: f32, radius: f32, theme: &Theme) -> Div {
    div().flex_none().w(px(width)).h(px(height)).rounded(px(radius)).bg(theme.chip)
}

pub fn circle(size: f32, theme: &Theme) -> Div {
    div().flex_none().size(px(size)).rounded_full().bg(theme.chip)
}

pub fn chips(theme: &Theme) -> Div {
    let widths = [44.0, 84.0, 64.0, 108.0, 72.0, 96.0, 60.0, 88.0];
    div().flex().gap_3().overflow_hidden().children(widths.map(|width| block(width, 32.0, 8.0, theme)))
}

pub fn grid(shape: &GridShape, theme: &Theme) -> Div {
    let picture = match shape.of {
        GridOf::Shorts => shape.card * 16.0 / 9.0,
        GridOf::Videos | GridOf::PlainVideos => shape.card / VIDEO_ASPECT,
    };
    let text = if shape.of == GridOf::Shorts { 66.0 } else { 86.0 };
    let line_height = picture + 12.0 + text + shape.line_gap;
    let lines = lines_in(shape.height, line_height);
    div().flex().flex_col().children((0..lines).map(|_| {
        let cards = (0..shape.columns).map(|_| {
            let card = div().w(px(shape.card)).flex_none().child(block(shape.card, picture, RADIUS, theme));
            card.child(
                div()
                    .flex()
                    .gap_3()
                    .pt_3()
                    .when(shape.of == GridOf::Videos, |line| line.child(circle(AVATAR, theme)))
                    .child(card_text(text, theme)),
            )
        });
        div().h(px(line_height)).flex_none().flex().gap(px(GAP)).children(cards)
    }))
}

fn card_text(height: f32, theme: &Theme) -> Div {
    let text = div().flex_1().min_w_0().h(px(height)).overflow_hidden();
    text.child(bar(0.9, 16.0, 22.0, theme)).child(bar(0.6, 16.0, 24.0, theme)).child(bar(0.45, 12.0, 20.0, theme))
}

// With the text beside the picture. `gap` is what lies between two of them.
pub fn rows(picture: f32, gap: f32, height: f32, theme: &Theme) -> Div {
    let picture_height = picture / VIDEO_ASPECT;
    let radius = if picture < 300.0 { SMALL_RADIUS } else { RADIUS };
    let title = if picture < 300.0 { 20.0 } else { 26.0 };
    let lines = lines_in(height, picture_height + gap);
    div().flex().flex_col().gap(px(gap)).children((0..lines).map(|_| {
        div()
            .flex_none()
            .flex()
            .gap_4()
            .h(px(picture_height))
            .child(block(picture, picture_height, radius, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(bar(0.7, title - 6.0, title, theme))
                    .child(bar(0.35, 12.0, 20.0, theme))
                    .child(bar(0.25, 12.0, 20.0, theme)),
            )
    }))
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a window has few lines")]
fn lines_in(height: f32, line: f32) -> usize {
    (height / line).ceil().clamp(1.0, 40.0) as usize
}
