use crate::{DefiniteLength, Pixels, TextStyle, Window, px};

/// How large text gets that asks for a size, as the person has set it in the system. Some systems let large text grow less
/// than small text, so this isn't only a factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSizes([f32; Self::SAMPLES.len()]);

impl TextSizes {
    /// The sizes that a platform tells the result of. Between two of them, sizes grow evenly.
    pub const SAMPLES: [f32; 9] = [8., 10., 12., 14., 18., 20., 24., 30., 100.];
    /// All text as large as it asks for.
    pub const USUAL: Self = Self(Self::SAMPLES);

    /// `sizes` has what becomes of each of [`TextSizes::SAMPLES`].
    pub const fn new(sizes: [f32; Self::SAMPLES.len()]) -> Self {
        Self(sizes)
    }

    /// All text that much larger or smaller.
    pub fn linear(factor: f32) -> Self {
        Self(Self::SAMPLES.map(|size| size * factor))
    }

    /// Whether text is as large as it asks for.
    pub fn are_usual(&self) -> bool {
        *self == Self::USUAL
    }

    /// How large text gets that asks for `size`.
    pub fn scaled(&self, size: Pixels) -> Pixels {
        if self.are_usual() {
            return size;
        }
        let (asked, got) = (&Self::SAMPLES, &self.0);
        let above = asked.partition_point(|sample| *sample < size.0);
        let last = asked.len() - 1;
        px(if above == 0 || above > last {
            let nearest = above.min(last);
            size.0 * got[nearest] / asked[nearest]
        } else {
            let share = (size.0 - asked[above - 1]) / (asked[above] - asked[above - 1]);
            got[above - 1] + (got[above] - got[above - 1]) * share
        })
    }

    // A line keeps its height in proportion to its letters.
    pub(crate) fn apply(&self, style: &mut TextStyle, rem_size: Pixels) {
        if self.are_usual() {
            return;
        }
        let asked = style.font_size.to_pixels(rem_size);
        if asked <= Pixels::ZERO {
            return;
        }
        let scaled = self.scaled(asked);
        if let DefiniteLength::Absolute(height) = style.line_height {
            style.line_height = (height.to_pixels(rem_size) * (scaled / asked)).into();
        }
        style.font_size = scaled.into();
    }
}

impl Default for TextSizes {
    fn default() -> Self {
        Self::USUAL
    }
}

impl Window {
    /// How large text in this window gets that asks for a size.
    pub fn text_sizes(&self) -> TextSizes {
        self.text_sizes
    }

    /// Lets all text in this window follow what the person has set in the system, which [`App::text_sizes`](crate::App::text_sizes)
    /// tells. Heights of lines grow with it, and nothing else does.
    pub fn set_text_sizes(&mut self, sizes: TextSizes) {
        if self.text_sizes != sizes {
            self.text_sizes = sizes;
            self.refresh();
        }
    }
}
