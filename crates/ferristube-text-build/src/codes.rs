use anyhow::{Context, Result};
use icu_locale_core::Locale;
use icu_plurals::{PluralCategory, PluralRules};

pub const FORMS: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];
pub const ZERO: usize = 0;
pub const OTHER: usize = 5;

// Which language steps in for another one, besides the one without its region. Files have the codes that YouTube uses.
pub const PARENTS: [(&str, &str); 3] = [("es-US", "es-419"), ("zh-HK", "zh-TW"), ("sr-Latn", "")];

// YouTube still uses some codes that Unicode has replaced.
pub fn standard(code: &str) -> &str {
    match code {
        "iw" => "he",
        "no" => "nb",
        "en-XA" => "en",
        "ar-XB" => "ar",
        code => code,
    }
}

pub fn parent(code: &str) -> Option<&str> {
    let parent = match PARENTS.iter().find(|(child, _)| *child == code) {
        Some((_, parent)) => parent,
        None => code.rsplit_once('-')?.0,
    };
    Some(parent).filter(|parent| !parent.is_empty())
}

pub fn rules(code: &str) -> Result<PluralRules> {
    let locale = Locale::try_from_str(standard(code)).with_context(|| format!("`{code}` is no language"))?;
    PluralRules::try_new_cardinal(locale.into()).with_context(|| format!("there are no plural rules for `{code}`"))
}

pub fn form(category: PluralCategory) -> usize {
    match category {
        PluralCategory::Zero => 0,
        PluralCategory::One => 1,
        PluralCategory::Two => 2,
        PluralCategory::Few => 3,
        PluralCategory::Many => 4,
        PluralCategory::Other => OTHER,
    }
}

// Those that a list of up to a thousand things can need, and `other`.
pub fn needed_forms(rules: &PluralRules) -> [bool; 6] {
    let mut needed = [false; 6];
    needed[OTHER] = true;
    for count in 0..=1000_u32 {
        needed[form(rules.category_for(count))] = true;
    }
    needed
}

pub fn known_forms(rules: &PluralRules) -> [bool; 6] {
    let mut known = [false; 6];
    (known[ZERO], known[OTHER]) = (true, true);
    for category in rules.categories() {
        known[form(category)] = true;
    }
    known
}
