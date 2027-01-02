use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;

use crate::catalog::{Catalog, Entry, Versions, by_text};
use crate::check::check;
use crate::codes::{parent, rules};
use crate::file::Flat;

// A file with translations, and beside it one with the English texts that they were made from. Whatever has another
// English text by now is out of date and isn't used.
#[derive(Default)]
struct Source {
    texts: BTreeMap<String, Versions>,
}

// What people have translated and approved, and drafts that nobody has read yet.
#[derive(Default)]
pub struct Translation {
    checked: Source,
    drafts: Source,
}

// A language with everything that steps in for what it lacks, except for English.
pub struct Language {
    pub slots: Vec<Option<String>>,
    // Of a hundred texts that it has to have, how many a person has read.
    pub checked: u8,
    pub missing: usize,
}

impl Source {
    fn read(
        catalog: &Catalog,
        code: &str,
        texts: &Flat<String>,
        from: &Flat<String>,
        problems: &mut Vec<String>,
    ) -> Self {
        let mut wrong = Vec::new();
        let mut current = by_text(texts, &mut wrong);
        let from = by_text(from, &mut wrong);
        let english: BTreeMap<_, _> = catalog.entries.iter().map(|entry| (&*entry.name, &entry.english)).collect();
        current.retain(|name, _| {
            let Some(from) = from.get(name) else {
                wrong.push(format!("{name}: nothing says which English text it was made from"));
                return false;
            };
            english.get(&**name) == Some(&from)
        });
        for (name, versions) in &current {
            let Some(entry) = catalog.entry(name) else { continue };
            wrong.extend(check(entry, versions, code).into_iter().map(|problem| format!("{name}: {problem}")));
        }
        problems.extend(wrong.into_iter().map(|problem| format!("{code}, {problem}")));
        Self { texts: current }
    }
}

impl Translation {
    // Each pair has the texts and what they were made from.
    pub fn read(
        catalog: &Catalog,
        code: &str,
        checked: [&Flat<String>; 2],
        drafts: [&Flat<String>; 2],
        problems: &mut Vec<String>,
    ) -> Self {
        Self {
            checked: Source::read(catalog, code, checked[0], checked[1], problems),
            drafts: Source::read(catalog, code, drafts[0], drafts[1], problems),
        }
    }

    pub fn read_folder(catalog: &Catalog, code: &str, folder: &Path, problems: &mut Vec<String>) -> Result<Self> {
        let file = |place: &str| Flat::read_file(&folder.join(place).join(format!("{code}.json")));
        let (checked, drafts) = ([file("")?, file("from")?], [file("drafts")?, file("drafts/from")?]);
        Ok(Self::read(catalog, code, [&checked[0], &checked[1]], [&drafts[0], &drafts[1]], problems))
    }
}

// For one text, the first that has it: this language, a person before a draft, and then the next one that steps in.
fn find<'a>(all: &'a BTreeMap<String, Translation>, code: &str, entry: &Entry) -> Option<(&'a Versions, String, bool)> {
    let mut code = Some(code);
    while let Some(now) = code {
        if let Some(translation) = all.get(now) {
            for (source, is_checked) in [(&translation.checked, true), (&translation.drafts, false)] {
                if let Some(versions) = source.texts.get(&entry.name) {
                    return Some((versions, now.to_owned(), is_checked));
                }
            }
        }
        code = parent(now);
    }
    None
}

impl Language {
    pub fn settle(catalog: &Catalog, code: &str, all: &BTreeMap<String, Translation>) -> Result<Self> {
        let found: Vec<_> = catalog.entries.iter().map(|entry| (entry, find(all, code, entry))).collect();
        // A window that protects people is in one language as a whole, and a person has read all of it.
        let mut is_read: BTreeMap<&str, bool> = BTreeMap::new();
        for (entry, found) in &found {
            if let Some(window) = &entry.note.window {
                *is_read.entry(window).or_insert(true) &= found.as_ref().is_some_and(|(_, _, is_checked)| *is_checked);
            }
        }
        let (mut slots, mut all, mut checked, mut missing) = (Vec::with_capacity(catalog.size), 0, 0, 0);
        for (entry, found) in found {
            let is_open = entry.note.window.as_deref().is_none_or(|window| is_read[window]);
            if entry.note.window.is_none() {
                all += 1;
                checked += usize::from(found.as_ref().is_some_and(|(_, _, is_checked)| *is_checked));
                missing += usize::from(found.is_none());
            }
            match found.filter(|_| is_open) {
                Some((versions, code, _)) => slots.extend(entry.fill(versions, &rules(&code)?)),
                None => slots.extend(vec![None; entry.size()]),
            }
        }
        let checked = u8::try_from(100 * checked / all.max(1)).unwrap_or(100);
        Ok(Self { slots, checked, missing })
    }
}
