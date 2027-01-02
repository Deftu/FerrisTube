use std::ops::RangeInclusive;

pub const FILE: usize = 64 << 10;
pub const DEPTH: usize = 6;
pub const NAMES: usize = 64;
pub const LIST: usize = 16;
pub const FAULTS: usize = 50;

pub const ID: RangeInclusive<usize> = 3..=40;
pub const LABEL: usize = 200;
pub const TEXT: usize = 2000;

pub const CORNER: RangeInclusive<f64> = 0.0..=48.0;
pub const GAP: RangeInclusive<f64> = 0.0..=32.0;
pub const MARGIN: RangeInclusive<f64> = 0.0..=48.0;
pub const LINE: RangeInclusive<f64> = 0.0..=4.0;
pub const CONTROL: RangeInclusive<f64> = 32.0..=64.0;
// What only looks small. The place that takes the press stays as large as it has to be.
pub const SMALL_CONTROL: RangeInclusive<f64> = 16.0..=64.0;
pub const TRACK: RangeInclusive<f64> = 2.0..=48.0;
pub const PILL: RangeInclusive<f64> = 0.0..=96.0;
pub const SWITCH_WIDTH: RangeInclusive<f64> = 24.0..=96.0;
pub const DOT: RangeInclusive<f64> = 0.0..=16.0;
pub const SHARE: RangeInclusive<f64> = 0.0..=1.0;
// More would hide the words.
pub const STATE: RangeInclusive<f64> = 0.0..=0.3;
pub const OFF: RangeInclusive<f64> = 0.2..=1.0;
pub const TIME: RangeInclusive<f64> = 0.0..=600.0;
pub const WEIGHT: RangeInclusive<f64> = 400.0..=700.0;
pub const SPACING: RangeInclusive<f64> = -0.5..=2.0;
pub const SMALLEST_LETTERS: f64 = 11.0;
// Of today's size.
pub const LETTERS: RangeInclusive<f64> = 0.8..=1.5;
// Of the letters' own size.
pub const LETTERS_LINE: RangeInclusive<f64> = 1.0..=2.0;

pub const SHADOWS: usize = 4;
pub const LAYERS: usize = 3;
pub const SHADOW_WAY: RangeInclusive<f64> = -32.0..=32.0;
pub const BLUR: RangeInclusive<f64> = 0.0..=32.0;
pub const SPREAD: RangeInclusive<f64> = -16.0..=16.0;

pub const PACKAGE: u64 = 8 << 20;
pub const PACKAGE_FILES: usize = 20;
pub const LICENSE: usize = 256 << 10;
pub const FAMILIES: usize = 3;
// Of all families together.
pub const FONTS: usize = 6;
pub const FONT: usize = 1 << 20;

// The writer works with differences of 16 bits, and letters reach up to three times this far.
pub const UNITS: RangeInclusive<u16> = 200..=4096;
pub const GLYPHS: u16 = 20_000;
pub const GLYPH_POINTS: usize = 5000;
pub const FONT_POINTS: usize = 1_000_000;
// Of pairs of letters, and of cells in the tables with them.
pub const KERNING: usize = 300_000;
pub const KERNING_TABLES: usize = 64;
