use std::ops::RangeInclusive;

use skrifa::{FontRef, GlyphId, MetadataProvider};

// Scripts in which each character stands for itself. All others need rules for joining letters or placing marks. Those
// rules are programs of a kind, which the systems' text code would have to run, so such scripts stay with the system's
// own fonts. So do emojis, and areas without a fixed meaning, in which a font could draw signs that look like ours.
const PLAIN: [RangeInclusive<u32>; 25] = [
    0x0020..=0x007e, // Latin
    0x00a0..=0x00ac,
    0x00ae..=0x02ff,
    0x0370..=0x0482, // Greek and Cyrillic
    0x048a..=0x052f,
    0x0531..=0x058a, // Armenian
    0x10a0..=0x10ff, // Georgian
    0x1c90..=0x1cbf,
    0x1d00..=0x1dbf,
    0x1e00..=0x1fff,
    0x2000..=0x200a, // Spaces and punctuation
    0x2010..=0x2027,
    0x202f..=0x205f,
    0x2070..=0x20cf,
    0x2100..=0x22ff, // Letter-like signs, numbers, arrows and mathematics
    0x2460..=0x24ff,
    0x2500..=0x25ff,
    0x2c60..=0x2c7f,
    0xa720..=0xa7ff,
    0xab30..=0xab6f,
    0xfb00..=0xfb06,
    0x3000..=0x3029, // Chinese, Japanese and Korean
    0x3030..=0x3096,
    0x309b..=0x31ff,
    0xff01..=0xffee,
];
// Too large to look through them for nothing, so one usual character stands for each.
const LARGE: [(u32, RangeInclusive<u32>); 3] =
    [(0x4e00, 0x4e00..=0x9fff), (0x4e00, 0x3400..=0x4dbf), (0xac00, 0xac00..=0xd7a3)];

// Each one that the font may draw, with its picture.
pub fn characters(font: &FontRef) -> Vec<(char, GlyphId)> {
    let map = font.charmap();
    let has = |sign: u32| map.map(sign).is_some();
    let large = LARGE.into_iter().filter(|(usual, _)| has(*usual)).map(|(_, range)| range);
    let signs = PLAIN.into_iter().chain(large).flatten().filter_map(char::from_u32);
    signs.filter_map(|sign| Some((sign, map.map(sign)?))).filter(|(_, glyph)| glyph.to_u32() != 0).collect()
}
