use skrifa::raw::tables::os2::SelectionFlags as GivenSelection;
use skrifa::raw::types::{FWord, Fixed, GlyphId16, NameId, Tag, UfWord};
use skrifa::raw::{FontRef, TableProvider};
use skrifa::{GlyphId, MetadataProvider};
use write_fonts::tables::cmap::Cmap;
use write_fonts::tables::gasp::{Gasp, GaspRange, GaspRangeBehavior};
use write_fonts::tables::glyf::{Bbox, GlyfLocaBuilder, Glyph};
use write_fonts::tables::head::{Flags, Head, MacStyle};
use write_fonts::tables::hhea::Hhea;
use write_fonts::tables::hmtx::{Hmtx, LongMetric};
use write_fonts::tables::maxp::Maxp;
use write_fonts::tables::name::{Name, NameRecord};
use write_fonts::tables::os2::{Os2, SelectionFlags};
use write_fonts::tables::post::Post;
use write_fonts::{FontBuilder, OffsetMarker};

use crate::font::FontFault;
use crate::font::characters::characters;
use crate::font::kerning::kerning;
use crate::font::outline::outline;
use crate::limits::{FONT_POINTS, GLYPHS, UNITS};

const BOLD: u16 = 700;
const REGULAR: u16 = 400;
// "May not be embedded", of the permissions in a font.
const RESTRICTED: u16 = 0x0002;

// All in heights of a letter.
const ABOVE: (f32, f32) = (0.5, 1.6);
const BELOW: (f32, f32) = (0.0, 0.8);
const WIDEST: f32 = 4.0;
const WIDTH: (f32, f32) = (0.05, 2.0);

// English on Windows, in UTF-16.
const WINDOWS: (u16, u16, u16) = (3, 1, 0x0409);

pub struct Rebuilt {
    pub data: Vec<u8>,
    pub weight: u16,
    pub characters: usize,
}

struct Metrics {
    units: u16,
    above: i16,
    below: i16,
    weight: u16,
    is_fixed: bool,
}

// Takes the letters out of a stranger's font and writes them into a new one. Nothing is copied byte by byte, so what the
// text code of a system gets to see has a form that we have chosen.
pub fn rebuild(data: &[u8], family: &str) -> Result<Rebuilt, FontFault> {
    check_kind(data)?;
    let font = FontRef::new(data).map_err(|_| FontFault::Damaged)?;
    let metrics = read_metrics(&font)?;
    let units = f32::from(metrics.units);
    let count = font.maxp().map_err(|_| FontFault::Damaged)?.num_glyphs();
    if count == 0 || count > GLYPHS {
        return Err(FontFault::TooMany);
    }

    let characters = characters(&font);
    let mut is_used = vec![false; usize::from(count)];
    for glyph in characters.iter().map(|(_, glyph)| *glyph).chain([GlyphId::NOTDEF]) {
        *is_used.get_mut(glyph.to_u32() as usize).ok_or(FontFault::Damaged)? = true;
    }

    let widths = font.hmtx().map_err(|_| FontFault::Damaged)?;
    let outlines = font.outline_glyphs();
    let (mut shapes, mut lines) = (GlyfLocaBuilder::new(), Vec::with_capacity(is_used.len()));
    let mut all: Option<Bbox> = None;
    let (mut points, mut most_points, mut most_contours) = (0, 0, 0);
    let mut is_seen = vec![false; is_used.len()];
    for ((index, is_used), is_seen) in (0..count).zip(&is_used).zip(&mut is_seen) {
        let glyph = GlyphId::from(index);
        let shape = if *is_used { outline(&outlines, glyph, metrics.units)? } else { None };
        let width = if *is_used { widths.advance(glyph).ok_or(FontFault::Damaged)? } else { 0 };
        if f32::from(width) > WIDEST * units {
            return Err(FontFault::Width);
        }
        let side = shape.as_ref().map_or(0, |shape| shape.bbox.x_min);
        lines.push(LongMetric::new(width, side));
        let shape = match shape {
            Some(shape) => {
                let count: usize = shape.contours.iter().map(|contour| contour.len()).sum();
                points += count;
                if points > FONT_POINTS {
                    return Err(FontFault::TooDetailed);
                }
                most_points = most_points.max(count);
                most_contours = most_contours.max(shape.contours.len());
                all = Some(all.map_or(shape.bbox, |all| all.union(shape.bbox)));
                *is_seen = true;
                Glyph::Simple(shape)
            }
            None => Glyph::Empty,
        };
        shapes.add_glyph(&shape).map_err(|_| FontFault::Damaged)?;
    }

    for sign in ('A'..='Z').chain('a'..='z').chain('0'..='9') {
        let known = characters.iter().find(|(known, _)| *known == sign).ok_or(FontFault::Missing(sign))?;
        let index = known.1.to_u32() as usize;
        if !is_seen.get(index).copied().unwrap_or_default() {
            return Err(FontFault::Empty(sign));
        }
        let width = lines.get(index).map_or(0.0, |line| f32::from(line.advance) / units);
        if !(WIDTH.0..=WIDTH.1).contains(&width) {
            return Err(FontFault::Width);
        }
    }

    let used: Vec<GlyphId16> =
        (0..count).zip(&is_used).filter(|(_, used)| **used).map(|(index, _)| index.into()).collect();
    let kerning = match font.gpos() {
        Ok(given) => kerning(&given, &used)?,
        Err(_) => None,
    };

    let all = all.unwrap_or_default();
    let (shapes, places, format) = shapes.build();
    let mut font = FontBuilder::new();
    let small = |count: usize| Some(u16::try_from(count).unwrap_or(u16::MAX));
    let widest = lines.iter().map(|line| line.advance).max().unwrap_or_default();
    let head = Head {
        font_revision: Fixed::from_i32(1),
        flags: Flags::from_bits_truncate(0b11),
        units_per_em: metrics.units,
        x_min: all.x_min,
        y_min: all.y_min,
        x_max: all.x_max,
        y_max: all.y_max,
        mac_style: if metrics.weight >= BOLD { MacStyle::BOLD } else { MacStyle::empty() },
        lowest_rec_ppem: 6,
        index_to_loc_format: format as i16,
        ..Head::default()
    };
    let hhea = Hhea {
        ascender: FWord::new(metrics.above),
        descender: FWord::new(-metrics.below),
        advance_width_max: UfWord::new(widest),
        min_left_side_bearing: FWord::new(all.x_min),
        x_max_extent: FWord::new(all.x_max),
        caret_slope_rise: 1,
        number_of_h_metrics: count,
        ..Hhea::default()
    };
    let maxp = Maxp {
        max_points: small(most_points),
        max_contours: small(most_contours),
        max_composite_points: Some(0),
        max_composite_contours: Some(0),
        max_zones: Some(2),
        max_twilight_points: Some(0),
        max_storage: Some(0),
        max_function_defs: Some(0),
        max_instruction_defs: Some(0),
        max_stack_elements: Some(0),
        max_size_of_instructions: Some(0),
        max_component_elements: Some(0),
        max_component_depth: Some(0),
        ..Maxp::new(count)
    };
    let post = Post { is_fixed_pitch: u32::from(metrics.is_fixed), ..Post::default() };
    // Smooth in both directions at every size, as there are no programs for a grid in it.
    let smooth = GaspRangeBehavior::GASP_DOGRAY | GaspRangeBehavior::GASP_SYMMETRIC_SMOOTHING;
    let gasp = Gasp::new(1, 1, vec![GaspRange::new(u16::MAX, smooth)]);
    let map = Cmap::from_mappings(characters.iter().copied()).map_err(|_| FontFault::Damaged)?;

    let written = (|| {
        font.add_table(&head)?
            .add_table(&hhea)?
            .add_table(&maxp)?
            .add_table(&system_metrics(&metrics, &characters, widest))?
            .add_table(&Hmtx::new(lines, Vec::new()))?
            .add_table(&map)?
            .add_table(&names(family, metrics.weight))?
            .add_table(&post)?
            .add_table(&gasp)?
            .add_table(&places)?
            .add_table(&shapes)?;
        kerning.as_ref().map(|kerning| font.add_table(kerning).map(drop)).transpose()
    })();
    written.map_err(|_| FontFault::Damaged)?;
    Ok(Rebuilt { data: font.build(), weight: metrics.weight, characters: characters.len() })
}

fn check_kind(data: &[u8]) -> Result<(), FontFault> {
    match data.get(..4) {
        Some([0, 1, 0, 0] | b"true") => Ok(()),
        Some(b"OTTO") => Err(FontFault::OpenType),
        Some(b"ttcf") => Err(FontFault::Collection),
        Some(b"wOFF" | b"wOF2") => Err(FontFault::Web),
        _ => Err(FontFault::NoFont),
    }
}

fn read_metrics(font: &FontRef) -> Result<Metrics, FontFault> {
    if font.data_for_tag(Tag::new(b"fvar")).is_some() {
        return Err(FontFault::Variable);
    }
    let damaged = |_| FontFault::Damaged;
    let (head, hhea) = (font.head().map_err(damaged)?, font.hhea().map_err(damaged)?);
    let os2 = font.os2().map_err(damaged)?;
    if os2.fs_type() & RESTRICTED != 0 {
        return Err(FontFault::Restricted);
    }
    if os2.fs_selection().intersects(GivenSelection::ITALIC | GivenSelection::OBLIQUE) {
        return Err(FontFault::Slanted);
    }
    let units = head.units_per_em();
    if !UNITS.contains(&units) {
        return Err(FontFault::Units);
    }
    let (above, below) = (hhea.ascender().to_i16(), hhea.descender().to_i16().saturating_neg());
    let share = |length: i16| f32::from(length) / f32::from(units);
    if !(ABOVE.0..=ABOVE.1).contains(&share(above)) || !(BELOW.0..=BELOW.1).contains(&share(below)) {
        return Err(FontFault::Lines);
    }
    let is_fixed = font.post().is_ok_and(|post| post.is_fixed_pitch() != 0);
    Ok(Metrics { units, above, below, weight: os2.us_weight_class().clamp(100, 900), is_fixed })
}

fn system_metrics(metrics: &Metrics, characters: &[(char, GlyphId)], widest: u16) -> Os2 {
    let tenth = (metrics.units / 10) as i16;
    let edge = |sign: Option<&(char, GlyphId)>| {
        sign.map_or(0, |(sign, _)| u16::try_from(u32::from(*sign)).unwrap_or(u16::MAX))
    };
    let style = match metrics.weight {
        REGULAR => SelectionFlags::REGULAR,
        BOLD.. => SelectionFlags::BOLD,
        _ => SelectionFlags::empty(),
    };
    Os2 {
        x_avg_char_width: i16::try_from(widest / 2).unwrap_or(i16::MAX),
        us_weight_class: metrics.weight,
        y_strikeout_size: tenth / 2,
        y_strikeout_position: tenth * 3,
        // Latin.
        ul_unicode_range_1: 0b1111,
        fs_selection: style | SelectionFlags::USE_TYPO_METRICS,
        us_first_char_index: edge(characters.first()),
        us_last_char_index: edge(characters.iter().max()),
        s_typo_ascender: metrics.above,
        s_typo_descender: -metrics.below,
        us_win_ascent: metrics.above.unsigned_abs(),
        us_win_descent: metrics.below.unsigned_abs(),
        ul_code_page_range_1: Some(1),
        ul_code_page_range_2: Some(0),
        ..Os2::default()
    }
}

// A family of four is all that some systems know, so the other weights also get a family name of their own.
fn names(family: &str, weight: u16) -> Name {
    let style = match weight {
        REGULAR => "Regular".to_owned(),
        BOLD => "Bold".to_owned(),
        weight => format!("W{weight}"),
    };
    let is_usual = matches!(weight, REGULAR | BOLD);
    let (old_family, old_style) =
        if is_usual { (family.to_owned(), style.clone()) } else { (format!("{family} {style}"), "Regular".to_owned()) };
    let compact: String = family.chars().filter(char::is_ascii_alphanumeric).collect();
    let mut names = vec![
        (NameId::FAMILY_NAME, old_family),
        (NameId::SUBFAMILY_NAME, old_style),
        (NameId::UNIQUE_ID, format!("{compact}-{style}")),
        (NameId::FULL_NAME, format!("{family} {style}")),
        (NameId::VERSION_STRING, "Version 1.000".to_owned()),
        (NameId::POSTSCRIPT_NAME, format!("{compact}-{style}")),
    ];
    if !is_usual {
        names.push((NameId::TYPOGRAPHIC_FAMILY_NAME, family.to_owned()));
        names.push((NameId::TYPOGRAPHIC_SUBFAMILY_NAME, style));
    }
    let (platform, encoding, language) = WINDOWS;
    let record = |(id, text)| NameRecord::new(platform, encoding, language, id, OffsetMarker::new(text));
    Name::new(names.into_iter().map(record).collect())
}
