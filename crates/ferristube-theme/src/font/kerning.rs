use skrifa::raw::tables::gpos::{Gpos as Given, PairPos as GivenPairs, PositionSubtables};
use skrifa::raw::types::{GlyphId, GlyphId16, Tag};
use write_fonts::tables::gpos::{
    Class1Record, Class2Record, Gpos, PairPos, PairSet, PairValueRecord, PositionLookup, PositionLookupList,
    ValueRecord,
};
use write_fonts::tables::layout::{
    Feature, FeatureList, FeatureRecord, LangSys, Lookup, LookupFlag, Script, ScriptList, ScriptRecord,
};

use crate::font::FontFault;
use crate::limits::{KERNING, KERNING_TABLES};

const KERN: Tag = Tag::new(b"kern");
const DEFAULT: Tag = Tag::new(b"DFLT");
const LATIN: Tag = Tag::new(b"latn");
// Of the scripts that we take letters of. They have to be in this order.
const SCRIPTS: [Tag; 4] = [DEFAULT, Tag::new(b"cyrl"), Tag::new(b"grek"), LATIN];

// Only the distances between two letters, copied number by number into tables of our own. None if the font has none.
// `glyphs` are the ones that are left of it, in order.
pub fn kerning(given: &Given, glyphs: &[GlyphId16]) -> Result<Option<Gpos>, FontFault> {
    let mut room = KERNING;
    let mut lookups = Vec::new();
    for index in kern_lookups(given).unwrap_or_default() {
        let lookup = given.lookup_list().and_then(|list| list.lookups().get(usize::from(index)));
        let subtables = lookup.and_then(|lookup| lookup.subtables()).map_err(|_| FontFault::Damaged)?;
        // Some fonts also move letters by other means, which only matter for other scripts.
        let PositionSubtables::Pair(subtables) = subtables else { continue };
        if subtables.len() > KERNING_TABLES || lookups.len() == KERNING_TABLES {
            return Err(FontFault::Kerning);
        }
        let mut pairs = Vec::with_capacity(subtables.len());
        for subtable in subtables.iter() {
            pairs.extend(copied(&subtable.map_err(|_| FontFault::Damaged)?, glyphs, &mut room)?);
        }
        if !pairs.is_empty() {
            lookups.push(PositionLookup::Pair(Lookup::new(LookupFlag::empty(), pairs)));
        }
    }
    if lookups.is_empty() {
        return Ok(None);
    }
    let all = (0..lookups.len()).filter_map(|index| u16::try_from(index).ok()).collect();
    let features = FeatureList::new(vec![FeatureRecord::new(KERN, Feature::new(None, all))]);
    let script = |tag| ScriptRecord::new(tag, Script::new(Some(LangSys::new(vec![0])), Vec::new()));
    let scripts = ScriptList::new(SCRIPTS.into_iter().map(script).collect());
    Ok(Some(Gpos::new(scripts, features, PositionLookupList::new(lookups))))
}

// Of the script that says most about the letters that we take.
fn kern_lookups(given: &Given) -> Option<Vec<u16>> {
    let (scripts, features) = (given.script_list().ok()?, given.feature_list().ok()?);
    let find = |tag| scripts.script_records().iter().find(|record| record.script_tag() == tag);
    let script = find(LATIN).or_else(|| find(DEFAULT))?.script(scripts.offset_data()).ok()?;
    let system = script.default_lang_sys()?.ok()?;
    let records = features.feature_records();
    let mut wanted = system.feature_indices().iter().filter_map(|index| records.get(usize::from(index.get())));
    let feature = wanted.find(|record| record.feature_tag() == KERN)?.feature(features.offset_data()).ok()?;
    Some(feature.lookup_list_indices().iter().map(|index| index.get()).collect())
}

fn copied(given: &GivenPairs, glyphs: &[GlyphId16], room: &mut usize) -> Result<Option<PairPos>, FontFault> {
    let mut take = |count: usize| -> Result<(), FontFault> {
        *room = room.checked_sub(count).ok_or(FontFault::Kerning)?;
        Ok(())
    };
    let value = |given: Option<i16>| ValueRecord::new().with_x_advance(given.unwrap_or_default());
    let nothing = ValueRecord::new;
    match given {
        GivenPairs::Format1(given) => {
            let coverage = given.coverage().map_err(|_| FontFault::Damaged)?;
            let sets = given.pair_sets();
            let (mut firsts, mut all) = (Vec::new(), Vec::new());
            for first in glyphs {
                let Some(index) = coverage.get(*first) else { continue };
                let set = sets.get(index as usize).map_err(|_| FontFault::Damaged)?;
                take(usize::from(set.pair_value_count()))?;
                let mut pairs: Vec<(GlyphId16, i16)> = Vec::new();
                for pair in set.pair_value_records().iter() {
                    let pair = pair.map_err(|_| FontFault::Damaged)?;
                    if glyphs.binary_search(&pair.second_glyph()).is_ok() {
                        pairs.push((pair.second_glyph(), pair.value_record1().x_advance().unwrap_or_default()));
                    }
                }
                pairs.sort_by_key(|(second, _)| *second);
                pairs.dedup_by_key(|(second, _)| *second);
                if !pairs.is_empty() {
                    let pairs =
                        pairs.into_iter().map(|(second, by)| PairValueRecord::new(second, value(Some(by)), nothing()));
                    firsts.push(*first);
                    all.push(PairSet::new(pairs.collect()));
                }
            }
            Ok((!firsts.is_empty()).then(|| PairPos::format_1(firsts.into_iter().collect(), all)))
        }
        GivenPairs::Format2(given) => {
            let coverage = given.coverage().map_err(|_| FontFault::Damaged)?;
            let first_classes = given.class_def1().map_err(|_| FontFault::Damaged)?;
            let second_classes = given.class_def2().map_err(|_| FontFault::Damaged)?;
            let (rows, columns) = (given.class1_count(), given.class2_count());
            take(usize::from(rows) * usize::from(columns))?;
            let firsts: Vec<GlyphId16> =
                glyphs.iter().copied().filter(|glyph| coverage.get(*glyph).is_some()).collect();
            if firsts.is_empty() || rows == 0 || columns == 0 {
                return Ok(None);
            }
            let classes = |glyph: &GlyphId16| (GlyphId::from(*glyph), first_classes.get(*glyph));
            let (rows, first) = renumbered(firsts.iter().map(classes), rows);
            let classes = |glyph: &GlyphId16| (GlyphId::from(*glyph), second_classes.get(*glyph));
            let (columns, second) = renumbered(glyphs.iter().map(classes), columns);
            let values = given.class_value_records();
            let cells = rows.iter().map(|row| {
                let cell = |column: &u16| {
                    let given = values.get(*row, *column).and_then(|[first, _]| first.x_advance());
                    Class2Record::new(value(given), nothing())
                };
                Class1Record::new(columns.iter().map(cell).collect())
            });
            Ok(Some(PairPos::format_2(
                firsts.into_iter().collect(),
                first.into_iter().collect(),
                second.into_iter().collect(),
                cells.collect(),
            )))
        }
        // For more than 65,535 glyphs, which is more than we take.
        _ => Ok(None),
    }
}

// Leaves out the classes that nothing is in any more, because the numbers may not have gaps. Returns what they were
// called before, and the class of each glyph. Class 0 is for all others. One past the end would have no row.
fn renumbered(glyphs: impl Iterator<Item = (GlyphId, u32)>, count: u16) -> (Vec<u16>, Vec<(GlyphId, u32)>) {
    let glyphs = glyphs.filter_map(|(glyph, class)| Some((glyph, u16::try_from(class).ok()?)));
    let glyphs: Vec<(GlyphId, u16)> = glyphs.filter(|(_, class)| (1..count).contains(class)).collect();
    let mut used: Vec<u16> = glyphs.iter().map(|(_, class)| *class).chain([0]).collect();
    used.sort_unstable();
    used.dedup();
    let number = |class: u16| used.binary_search(&class).ok().and_then(|index| u32::try_from(index).ok());
    let glyphs = glyphs.into_iter().filter_map(|(glyph, class)| Some((glyph, number(class)?))).collect();
    (used, glyphs)
}
