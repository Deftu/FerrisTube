use material_colors::hct::Hct;

use crate::color::Color;

pub(crate) const GROUPS: [&str; 6] = ["primary", "secondary", "tertiary", "neutral", "variant", "error"];

const ERROR: (f64, f64) = (25.0, 84.0);

// Groups of colours, each with every tone from 0 (black) to 100 (white).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    // Hue and strength, in the order of `GROUPS`.
    groups: [(f64, f64); 6],
}

impl Palette {
    // All of them from one colour, by the rules behind Material's own violet. Google's rules of 2025 pick other tones
    // for each place and each hue, which the fixed tones of a theme can't say.
    pub fn of(color: Color) -> Self {
        let color = color.to_hct();
        let (hue, strength) = (color.get_hue(), color.get_chroma());
        let third = (hue + 60.0) % 360.0;
        Self { groups: [(hue, strength.max(48.0)), (hue, 16.0), (third, 24.0), (hue, 6.0), (hue, 8.0), ERROR] }
    }

    // From a system that has worked them out itself: one colour of each group but `error`. The middle tone says most
    // about a group.
    pub fn of_groups(colors: [Color; 5]) -> Self {
        let [primary, secondary, tertiary, neutral, variant] = colors.map(|color| {
            let color = color.to_hct();
            (color.get_hue(), color.get_chroma())
        });
        Self { groups: [primary, secondary, tertiary, neutral, variant, ERROR] }
    }

    pub(crate) fn tone(&self, group: usize, tone: u8) -> Option<Color> {
        let (hue, strength) = *self.groups.get(group)?;
        Some(Color::from_hct(Hct::from(hue, strength, f64::from(tone))))
    }
}
