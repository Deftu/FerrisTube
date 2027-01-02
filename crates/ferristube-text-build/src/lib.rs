mod catalog;
mod check;
mod code;
mod codes;
mod file;
mod language;
mod letters;
mod made_up;
mod pack;
mod template;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{read_dir, read_to_string, write};
use std::iter::repeat_n;
use std::path::Path;

use anyhow::{Context, Result};

pub use crate::catalog::Catalog;
use crate::catalog::fail;
use crate::code::Packed;
pub use crate::codes::standard;
pub use crate::file::Flat;
pub use crate::language::{Language, Translation};
use crate::letters::is_right_to_left;
use crate::made_up::{LONG, TURNED, make};
use crate::pack::{encode, pack};

// Reads the texts in `folder` and writes the code and the packed languages for `ferristube-text` into `out`. The two
// made-up languages are for checks of the app, and never for people.
pub fn build(folder: &Path, out: &Path, has_made_up: bool) -> Result<()> {
    let read = |file: &str| read_to_string(folder.join(file)).with_context(|| format!("reading {file}"));
    let catalog = Catalog::read(&read("en.json")?, &read("notes/en.json")?)?;
    let mut problems = Vec::new();
    let mut translations = BTreeMap::new();
    for code in codes_in(folder)? {
        let translation = Translation::read_folder(&catalog, &code, folder, &mut problems)?;
        translations.insert(code, translation);
    }
    fail(&problems)?;
    // Only those that somebody has looked at in the app.
    let shown: Vec<String> = serde_json::from_str(&read("notes/languages.json")?).context("reading the languages")?;
    let mut languages = Vec::new();
    for code in &shown {
        let language = Language::settle(&catalog, code, &translations)?;
        if language.missing > 0 {
            println!("cargo:warning={code} lacks {} texts, which stay English", language.missing);
        }
        languages.push(save(out, code, language.checked, &language.pack(&catalog)?)?);
    }
    for code in [LONG, TURNED].into_iter().filter(|_| has_made_up) {
        languages.push(save(out, code, 100, &made_up(&catalog, code)?)?);
    }
    write(out.join("texts.rs"), code::write(&catalog, &languages)?).context("writing the code")
}

fn codes_in(folder: &Path) -> Result<BTreeSet<String>> {
    let mut codes = BTreeSet::new();
    for folder in [folder.to_owned(), folder.join("drafts")].iter().filter(|folder| folder.exists()) {
        for file in read_dir(folder).with_context(|| format!("looking into {}", folder.display()))? {
            let path = file?.path();
            if path.extension().is_some_and(|ending| ending == "json") {
                codes.extend(path.file_stem().and_then(|name| name.to_str()).map(str::to_owned));
            }
        }
    }
    codes.remove("en");
    Ok(codes)
}

fn save(out: &Path, code: &str, checked: u8, packed: &[u8]) -> Result<Packed> {
    let file = format!("{code}.texts");
    write(out.join(&file), packed).with_context(|| format!("writing {file}"))?;
    let (code, standard) = (code.to_owned(), standard(code).to_owned());
    Ok(Packed { is_right_to_left: is_right_to_left(&code), code, standard, checked, file })
}

pub fn made_up(catalog: &Catalog, code: &str) -> Result<Vec<u8>> {
    pack(&make(catalog, code).map_err(anyhow::Error::msg)?)
}

impl Language {
    pub fn pack(&self, catalog: &Catalog) -> Result<Vec<u8>> {
        let entries = catalog.entries.iter().flat_map(|entry| repeat_n(entry, entry.size()));
        let slots = entries
            .zip(&self.slots)
            .map(|(entry, slot)| slot.as_ref().map(|text| encode(entry, text)).transpose().map_err(anyhow::Error::msg));
        pack(&slots.collect::<Result<Vec<_>>>()?)
    }
}
