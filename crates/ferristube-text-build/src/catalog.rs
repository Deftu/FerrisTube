use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use icu_plurals::PluralRules;
use serde::Deserialize;

use crate::codes::{FORMS, OTHER, ZERO, form, known_forms, needed_forms, rules};
use crate::file::Flat;
use crate::letters::{is_hidden, length};
use crate::template::{Template, is_name};

pub const COUNT: &str = "count";
const MOST_PLACES: usize = 8;
// Names of areas and texts become names in Rust.
const KEYWORDS: &str = " as async await box break const continue crate do dyn else enum extern false final fn for gen if \
    impl in let loop macro match mod move mut override priv pub ref return self static struct super trait true try \
    type typeof unsafe unsized use virtual where while yield abstract become ";

// What somebody who translates a text has to know, and what the checks can't see in it.
#[derive(Clone, Debug, Default)]
pub struct Note {
    pub text: String,
    // The most letters that there is room for.
    pub max: Option<usize>,
    // The window that it belongs to, if a wrong word there could do harm.
    pub window: Option<String>,
    // YouTube's own word comes first, as soon as an answer has had it.
    pub is_stand_in: bool,
    pub variants: Vec<String>,
    // Names that a translation may have although English doesn't.
    pub may_say: Vec<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawNote {
    Short(String),
    Long(LongNote),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LongNote {
    note: String,
    max: Option<usize>,
    window: Option<String>,
    #[serde(default)]
    stand_in: bool,
    #[serde(default)]
    variants: Vec<String>,
    #[serde(default)]
    may_say: Vec<String>,
}

impl From<RawNote> for Note {
    fn from(note: RawNote) -> Self {
        match note {
            RawNote::Short(text) => Self { text, ..Self::default() },
            RawNote::Long(long) => Self {
                text: long.note,
                max: long.max,
                window: long.window,
                is_stand_in: long.stand_in,
                variants: long.variants,
                may_say: long.may_say,
            },
        }
    }
}

// The versions of one text, by what follows its name: nothing, `one`, `video` or `video.one`.
pub type Versions = BTreeMap<String, String>;

// One text with everything that English says about it.
pub struct Entry {
    pub name: String,
    pub note: Note,
    // `count` is the first one if it's there. The others are in the order of the alphabet, as the order in the sentence
    // may change.
    pub places: Vec<String>,
    pub links: Vec<String>,
    pub has_count: bool,
    // `other` is the last one. Empty without variants.
    pub variants: Vec<String>,
    pub english: Versions,
    // The place of its first version in the packed list.
    pub first: usize,
}

pub struct Catalog {
    pub entries: Vec<Entry>,
    pub size: usize,
}

// "queue.videos.one" is the version "one" of the text "queue.videos".
pub fn split_name(key: &str) -> Option<(&str, &str)> {
    let area_end = key.find('.')?;
    let rest = &key[area_end + 1..];
    Some(match rest.find('.') {
        Some(end) => (&key[..area_end + 1 + end], &rest[end + 1..]),
        None => (key, ""),
    })
}

pub fn by_text(texts: &Flat<String>, problems: &mut Vec<String>) -> BTreeMap<String, Versions> {
    let mut all: BTreeMap<String, Versions> = BTreeMap::new();
    for (key, text) in &texts.0 {
        match split_name(key) {
            Some((name, version)) => {
                all.entry(name.to_owned()).or_default().insert(version.to_owned(), text.clone());
            }
            None => problems.push(format!("{key}: a name has an area and a dot, like `queue.empty`")),
        }
    }
    all
}

impl Catalog {
    pub fn read(english: &str, notes: &str) -> Result<Self> {
        let english = Flat::<String>::read(english).context("reading the English texts")?;
        let notes = Flat::<RawNote>::read(notes).context("reading the notes")?;
        Self::new(&english, notes.0.into_iter().map(|(name, note)| (name, note.into())).collect())
    }

    pub fn new(english: &Flat<String>, mut notes: BTreeMap<String, Note>) -> Result<Self> {
        let mut problems = Vec::new();
        let rules = rules("en")?;
        let (mut entries, mut size) = (Vec::new(), 0);
        for (name, versions) in by_text(english, &mut problems) {
            let Some(note) = notes.remove(&name).filter(|note| !note.text.trim().is_empty()) else {
                problems.push(format!("{name}: has no note. Say where it is and what goes into its places"));
                continue;
            };
            let entry = Entry::new(name, note, versions, size);
            size += entry.size();
            entry.check(&rules, &mut problems);
            entries.push(entry);
        }
        problems.extend(notes.keys().map(|name| format!("{name}: has a note, but there is no such text")));
        if size > usize::from(u16::MAX) {
            problems.push(format!("{size} versions of texts are too many for a number of two bytes"));
        }
        fail(&problems)?;
        Ok(Self { entries, size })
    }

    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.name == name)
    }
}

pub(crate) fn fail(problems: &[String]) -> Result<()> {
    ensure!(problems.is_empty(), "{} problems with the texts:\n  {}", problems.len(), problems.join("\n  "));
    Ok(())
}

impl Entry {
    fn new(name: String, note: Note, english: Versions, first: usize) -> Self {
        let mut variants = note.variants.clone();
        if !variants.is_empty() {
            variants.push("other".to_owned());
        }
        let has_count = english.keys().any(|version| {
            let last = version.rsplit('.').next().unwrap_or_default();
            FORMS.contains(&last) && (variants.is_empty() || version.contains('.'))
        });
        let templates: Vec<_> = english.values().filter_map(|text| Template::read(text).ok()).collect();
        let sorted = |names: Vec<&String>| {
            let mut names: Vec<_> = names.into_iter().cloned().collect();
            names.sort();
            names.dedup();
            names
        };
        let mut places = sorted(templates.iter().flat_map(Template::places).collect());
        places.retain(|place| place != COUNT);
        if has_count {
            places.insert(0, COUNT.to_owned());
        }
        let links = sorted(templates.iter().flat_map(Template::links).collect());
        Self { name, note, places, links, has_count, variants, english, first }
    }

    pub fn size(&self) -> usize {
        self.variants.len().max(1) * self.forms()
    }

    pub fn forms(&self) -> usize {
        if self.has_count { FORMS.len() } else { 1 }
    }

    // Which variant and which form. Every language may leave out variants, but not make up new ones.
    pub fn version(&self, version: &str) -> Result<(usize, usize), String> {
        let (variant, form) = match (self.variants.is_empty(), self.has_count) {
            (true, false) => ("", ""),
            (true, true) => ("", version),
            (false, false) => (version, ""),
            (false, true) => {
                version.split_once('.').ok_or_else(|| format!("`{version}` lacks the form of a number"))?
            }
        };
        if self.variants.is_empty() && !self.has_count && !version.is_empty() {
            return Err(format!("`{version}` is no version of it. Variants have to be listed in its note"));
        }
        let variant_at = if self.variants.is_empty() {
            0
        } else {
            let at = self.variants.iter().position(|known| known == variant);
            at.ok_or_else(|| format!("`{variant}` isn't one of its variants"))?
        };
        let form_at = if self.has_count {
            let at = FORMS.iter().position(|known| *known == form);
            at.ok_or_else(|| format!("`{form}` is no plural form"))?
        } else {
            0
        };
        Ok((variant_at, form_at))
    }

    fn check(&self, rules: &PluralRules, problems: &mut Vec<String>) {
        let mut tell = |problem: String| problems.push(format!("{}: {problem}", self.name));
        for part in self.name.split('.') {
            if !is_name(part) || KEYWORDS.contains(&format!(" {part} ")) {
                tell(format!("`{part}` can't be a name. Use small letters, numbers and _, and no word of Rust"));
            }
        }
        for name in self.note.variants.iter().chain(&self.places).chain(&self.links) {
            if !is_name(name)
                || KEYWORDS.contains(&format!(" {name} "))
                || (name == "text" && self.links.contains(name))
            {
                tell(format!("`{name}` can't be a name in Rust"));
            }
        }
        if self.note.variants.iter().any(|variant| FORMS.contains(&&**variant)) {
            tell("a variant can't be called like a plural form".to_owned());
        }
        if self.places.len() > MOST_PLACES || self.links.len() > MOST_PLACES {
            tell(format!("has more than {MOST_PLACES} places or links"));
        }
        for place in &self.places {
            if !self.note.text.contains(&format!("{{{place}}}")) {
                tell(format!("its note doesn't say what {{{place}}} is"));
            }
        }
        for link in &self.links {
            if !self.note.text.contains(&format!("<{link}>")) {
                tell(format!("its note doesn't say where <{link}> leads"));
            }
        }
        for problem in self.missing_versions(&self.english, &needed_forms(rules), &known_forms(rules)) {
            tell(problem);
        }
        for (version, text) in &self.english {
            let at = if version.is_empty() { String::new() } else { format!("in `{version}`, ") };
            let template = match Template::read(text) {
                Ok(template) => template,
                Err(problem) => {
                    tell(format!("{at}{problem}"));
                    continue;
                }
            };
            if !self.has_count && template.places().any(|place| place == COUNT) {
                tell(format!("{at}{{count}} needs plural forms: `{}.one` and `{}.other`", self.name, self.name));
            } else {
                for problem in self.places_problems(&template) {
                    tell(format!("{at}{problem}"));
                }
            }
            if text.trim() != text || text.is_empty() {
                tell(format!("{at}begins or ends with a space. Half a sentence can't be translated"));
            }
            if text.contains("(s)") {
                tell(format!("{at}\"(s)\" can't be translated. Use {{count}} and plural forms"));
            }
            if let Some(hidden) = text.chars().find(|letter| is_hidden(*letter, "en")) {
                tell(format!("{at}has the hidden sign U+{:04X}", u32::from(hidden)));
            }
            let length = length(&template.seen());
            if let Some(max) = self.note.max.filter(|max| length > *max) {
                tell(format!("{at}has {length} letters, and there is room for {max}"));
            }
        }
    }

    // `other` steps in for whatever else is missing, so it has to be there.
    pub fn missing_versions(&self, versions: &Versions, needed: &[bool; 6], known: &[bool; 6]) -> Vec<String> {
        let mut problems = Vec::new();
        let mut there = vec![[false; 6]; self.variants.len().max(1)];
        for version in versions.keys() {
            match self.version(version) {
                Ok((variant, form)) => {
                    there[variant][form] = true;
                    if self.has_count && !known[form] {
                        problems.push(format!("`{version}` is never used in this language"));
                    }
                }
                Err(problem) => problems.push(problem),
            }
        }
        let last = there.len() - 1;
        for (variant, forms) in there.iter().enumerate() {
            if variant != last && !forms.contains(&true) {
                continue;
            }
            let wanted = |form: usize| if self.has_count { needed[form] } else { form == 0 };
            for form in (0..6).filter(|form| wanted(*form) && !forms[*form]) {
                let variant = self.variants.get(variant).map(String::as_str);
                let form = self.has_count.then(|| FORMS[form]);
                let name: Vec<_> = variant.into_iter().chain(form).collect();
                problems.push(format!("`{}` is missing", name.join(".")));
            }
        }
        problems
    }

    // Every version says the same as the others, so it has the same places. Only the number may be a word: "One video".
    pub fn places_problems(&self, template: &Template) -> Vec<String> {
        let mut problems = Vec::new();
        for (names, found, kind) in [
            (&self.places, template.places().collect::<Vec<_>>(), ("{", "}")),
            (&self.links, template.links().collect(), ("<", ">")),
        ] {
            let (open, close) = kind;
            for name in names {
                let times = found.iter().filter(|there| **there == name).count();
                if times == 0 && !(self.has_count && name == COUNT) {
                    problems.push(format!("lacks {open}{name}{close}"));
                }
                if times > 1 {
                    problems.push(format!("has {open}{name}{close} {times} times"));
                }
            }
            for name in found.iter().filter(|name| !names.contains(name)) {
                problems.push(format!("has {open}{name}{close}, which English doesn't"));
            }
        }
        problems
    }

    // One text for each place in the packed list: what a language doesn't have itself is filled with what steps in.
    pub fn fill(&self, versions: &Versions, rules: &PluralRules) -> Vec<Option<String>> {
        let forms = self.forms();
        let mut slots = vec![None; self.size()];
        for (version, text) in versions {
            if let Ok((variant, form)) = self.version(version) {
                slots[variant * forms + form] = Some(text.clone());
            }
        }
        if self.has_count {
            let of_none = form(rules.category_for(0_u32));
            for slots in slots.chunks_mut(forms) {
                // The first one is for 0, whatever the language calls that form.
                if slots[ZERO].is_none() {
                    slots[ZERO] = slots[of_none].clone();
                }
                let other = slots[OTHER].clone();
                slots.iter_mut().filter(|slot| slot.is_none()).for_each(|slot| slot.clone_from(&other));
            }
        }
        let other = slots[slots.len() - forms..].to_vec();
        for (at, slot) in slots.iter_mut().enumerate().filter(|(_, slot)| slot.is_none()) {
            slot.clone_from(&other[at % forms]);
        }
        slots
    }
}
