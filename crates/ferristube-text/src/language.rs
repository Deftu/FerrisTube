use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use icu_locale_core::Locale;
use icu_plurals::{PluralCategory, PluralRules, PluralRulesPreferences};
use miniz_oxide::inflate::decompress_to_vec_with_limit;

use crate::texts::{BLOCKS, ENGLISH, LANGUAGES, PARENTS};

const LARGEST: usize = 4 << 20;
const NOTHING: u16 = u16::MAX;
// Checks bring languages of their own.
const SPARE: usize = if cfg!(feature = "made-up") { 32 } else { 0 };
const NONE: usize = usize::MAX;

// A language as the build has packed it.
#[allow(dead_code, reason = "there is none before the first translation")]
pub(crate) struct Block {
    pub(crate) code: &'static str,
    // How Unicode calls it.
    pub(crate) standard: &'static str,
    pub(crate) is_right_to_left: bool,
    pub(crate) checked: u8,
    pub(crate) packed: &'static [u8],
}

pub(crate) struct Language {
    texts: Box<[Option<&'static str>]>,
    rules: Option<PluralRulesPreferences>,
    pub(crate) is_right_to_left: bool,
}

// Each language is unpacked once, when somebody first chooses it, and then stays. So texts can be handed out for good.
static KNOWN: [OnceLock<Option<Language>>; LANGUAGES + SPARE] = [const { OnceLock::new() }; LANGUAGES + SPARE];
static ACTIVE: AtomicUsize = AtomicUsize::new(NONE);

// A language that the texts of the app are in, besides English.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Translated {
    pub code: &'static str,
    // Of a hundred texts, how many a person has read. The others are drafts.
    pub checked: u8,
}

pub fn translated() -> impl Iterator<Item = Translated> {
    BLOCKS.iter().map(|block| Translated { code: block.code, checked: block.checked })
}

// With a code of YouTube's, like "de" or "es-US". English steps in if there is no text in it.
pub fn choose(code: &str) {
    let mut wanted = Some(code);
    let mut found = NONE;
    while let Some(code) = wanted {
        if let Some(at) = BLOCKS.iter().position(|block| block.code == code) {
            found = at;
            break;
        }
        wanted = parent(code);
    }
    if let Some(block) = BLOCKS.get(found) {
        KNOWN[found].get_or_init(|| Language::unpack(block.packed, block.standard, block.is_right_to_left));
    }
    ACTIVE.store(found, Ordering::Release);
}

fn parent(code: &str) -> Option<&str> {
    let parent = match PARENTS.iter().find(|(child, _)| *child == code) {
        Some((_, parent)) => parent,
        None => code.rsplit_once('-')?.0,
    };
    Some(parent).filter(|parent| !parent.is_empty())
}

// Puts a language into one of the places for checks and chooses it. Nothing happens if it's damaged.
#[cfg(feature = "made-up")]
pub fn try_on(place: usize, packed: &[u8], standard: &str, is_right_to_left: bool) -> bool {
    let Some(known) = KNOWN.get(LANGUAGES + place) else { return false };
    let is_there = known.get_or_init(|| Language::unpack(packed, standard, is_right_to_left)).is_some();
    if is_there {
        ACTIVE.store(LANGUAGES + place, Ordering::Release);
    }
    is_there
}

// Nothing stands for English.
pub(crate) fn active() -> Option<&'static Language> {
    KNOWN.get(ACTIVE.load(Ordering::Acquire))?.get()?.as_ref()
}

pub(crate) fn own(at: u16) -> Option<&'static str> {
    active()?.texts.get(usize::from(at)).copied().flatten()
}

// Of the texts, and not of the page, which follows YouTube's language.
pub fn is_right_to_left() -> bool {
    active().is_some_and(|language| language.is_right_to_left)
}

impl Language {
    fn unpack(packed: &[u8], standard: &str, is_right_to_left: bool) -> Option<Self> {
        let block = decompress_to_vec_with_limit(packed, LARGEST).ok()?;
        let (counts, rest) = block.split_at_checked(4)?;
        let counts: Vec<_> = numbers(counts).collect();
        let (versions, count) = (usize::from(counts[0]), usize::from(counts[1]));
        let (places, rest) = rest.split_at_checked(2 * versions)?;
        let (lengths, texts) = rest.split_at_checked(2 * count)?;
        // It may be from another list of texts than the app's, if a check brings it.
        if versions != ENGLISH.len() {
            return None;
        }
        let mut rest: &'static str = String::from_utf8(texts.to_vec()).ok()?.leak();
        let mut known = Vec::with_capacity(count);
        for length in numbers(lengths) {
            let (text, after) = rest.split_at_checked(length.into())?;
            known.push(text);
            rest = after;
        }
        let texts = numbers(places).map(|place| match place {
            NOTHING => Some(None),
            place => known.get(usize::from(place)).map(|text| Some(*text)),
        });
        let rules = Locale::try_from_str(standard).ok().map(PluralRulesPreferences::from);
        Some(Self { texts: texts.collect::<Option<_>>()?, rules, is_right_to_left })
    }

    pub(crate) fn has(&self, at: u16) -> bool {
        self.texts.get(usize::from(at)).is_some_and(Option::is_some)
    }

    // The place of the form among the six of a text. The first one is always for 0.
    pub(crate) fn form(&self, count: u64) -> u16 {
        if count == 0 {
            return 0;
        }
        let rules = self.rules.and_then(|rules| PluralRules::try_new_cardinal(rules).ok());
        match rules.map_or(PluralCategory::Other, |rules| rules.category_for(count)) {
            PluralCategory::Zero => 0,
            PluralCategory::One => 1,
            PluralCategory::Two => 2,
            PluralCategory::Few => 3,
            PluralCategory::Many => 4,
            PluralCategory::Other => OTHER,
        }
    }
}

pub(crate) const OTHER: u16 = 5;

pub(crate) fn english_form(count: u64) -> u16 {
    if count == 1 { 1 } else { OTHER }
}

fn numbers(bytes: &[u8]) -> impl Iterator<Item = u16> {
    bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair))
}
