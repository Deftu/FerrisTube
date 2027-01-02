use std::fmt::{Display, Formatter, Result};

use material_colors::color::Rgb;
use material_colors::hct::Hct;

// Each part from 0 to 1, as the apps draw them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const CLEAR: Self = Self { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

    pub fn rgb(hex: u32) -> Self {
        Self::rgba(hex << 8 | 0xff)
    }

    pub fn rgba(hex: u32) -> Self {
        let [r, g, b, a] = hex.to_be_bytes().map(|part| f32::from(part) / 255.0);
        Self { r, g, b, a }
    }

    // `#rrggbb` or `#rrggbbaa`.
    pub fn parse(code: &str) -> Option<Self> {
        let digits = code.strip_prefix('#').filter(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()))?;
        let number = u32::from_str_radix(digits, 16).ok()?;
        match digits.len() {
            6 => Some(Self::rgb(number)),
            8 => Some(Self::rgba(number)),
            _ => None,
        }
    }

    pub fn with_share(self, share: f32) -> Self {
        Self { a: self.a * share, ..self }
    }

    pub fn is_clear(self) -> bool {
        self.a <= 0.0
    }

    pub fn over(self, below: Self) -> Self {
        let a = self.a + below.a * (1.0 - self.a);
        if a <= 0.0 {
            return Self::CLEAR;
        }
        let part = |top: f32, low: f32| (top * self.a + low * below.a * (1.0 - self.a)) / a;
        Self { r: part(self.r, below.r), g: part(self.g, below.g), b: part(self.b, below.b), a }
    }

    pub fn mixed(self, other: Self, share: f32) -> Self {
        let part = |one: f32, other: f32| one + (other - one) * share.min(1.0);
        Self { r: part(self.r, other.r), g: part(self.g, other.g), b: part(self.b, other.b), a: self.a }
    }

    // As WCAG counts it, from 1 to 21. Both have to be full colours.
    pub fn contrast(self, other: Self) -> f32 {
        let (one, other) = (self.luminance(), other.luminance());
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }

    pub(crate) fn luminance(self) -> f32 {
        let part = |part: f32| {
            if part <= 0.04045 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(self.r) + 0.7152 * part(self.g) + 0.0722 * part(self.b)
    }

    fn bytes(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a].map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    pub(crate) fn from_hct(color: Hct) -> Self {
        Self::rgb(Rgb::from(color).as_u32())
    }

    pub(crate) fn to_hct(self) -> Hct {
        let [r, g, b, _] = self.bytes();
        Hct::new(Rgb::new(r, g, b))
    }
}

impl Display for Color {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result {
        let [r, g, b, a] = self.bytes();
        write!(formatter, "#{r:02x}{g:02x}{b:02x}")?;
        if a < 255 { write!(formatter, "{a:02x}") } else { Ok(()) }
    }
}
