use std::cell::Cell;

use gpui::{App, Styled, TextSizes, Window, px};

thread_local! {
    // All that draws is on one thread, and most of it only knows the theme.
    #[allow(clippy::missing_const_for_thread_local, reason = "it is const, but Android's thread_local! hides that from Clippy")]
    static SIZES: Cell<TextSizes> = const { Cell::new(TextSizes::USUAL) };
}

// Of the usual size. From here on, there's no room for some things beside each other.
const LARGE: f32 = 1.3;
// How high GPUI makes a line that has no height of its own.
const LEADING: f32 = std::f32::consts::GOLDEN_RATIO;
pub const TEXT: f32 = 14.0;

// As the person has set it in the phone's settings.
pub fn follow(window: &mut Window, cx: &App) {
    set(cx.text_sizes(), window);
}

pub fn set(sizes: TextSizes, window: &mut Window) {
    SIZES.set(sizes);
    window.set_text_sizes(sizes);
}

pub fn are_usual() -> bool {
    SIZES.get().are_usual()
}

pub fn are_large() -> bool {
    scaled(TEXT) >= TEXT * LARGE
}

pub fn scaled(letters: f32) -> f32 {
    f32::from(SIZES.get().scaled(px(letters)))
}

// What becomes of a length that belongs to letters of this size.
pub fn beside(letters: f32, length: f32) -> f32 {
    if are_usual() { length } else { length * scaled(letters) / letters }
}

// What is `height` high at the usual size, and has lines in it with letters of a size and a height.
pub fn grown(height: f32, lines: &[(f32, f32)]) -> f32 {
    let more: f32 = lines.iter().map(|(letters, line)| beside(*letters, *line) - line).sum();
    height + more.max(0.0)
}

// A row that is `height` high, or as high as all of its lines and the `space` around them. For lists whose rows have to be
// of one height.
pub fn grown_row(height: f32, space: f32, lines: &[(f32, f32)]) -> f32 {
    if are_usual() {
        height
    } else {
        height.max(space + lines.iter().map(|(letters, line)| beside(*letters, *line)).sum::<f32>())
    }
}

// What is `height` high, or as high as a line without a height of its own.
pub fn around(height: f32, letters: f32) -> f32 {
    if are_usual() { height } else { height.max((scaled(letters) * LEADING).ceil()) }
}

pub trait Grows: Styled {
    // As high as this, or as what is in it if letters are larger.
    fn tall(self, height: f32) -> Self {
        if are_usual() { self.h(px(height)) } else { self.min_h(px(height)) }
    }
}

impl<T: Styled> Grows for T {}
