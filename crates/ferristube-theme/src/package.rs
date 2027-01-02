use std::thread::scope;

use ferristube_package::{Limits, is_file_name, is_website, unpack};
use sha2::{Digest, Sha256};

use crate::fault::{Faults, Problem, Wanted, quoted};
use crate::font::{Credit, Font, FontFault, rebuild};
use crate::limits::{FAMILIES, FILE, FONT, FONTS, LABEL, LICENSE, PACKAGE, PACKAGE_FILES};
use crate::look::OwnFamily;
use crate::reader::Reader;
use crate::theme::{is_id, is_label};
use crate::tree::{Node, Value};

const TEXT_NAME: &str = "theme.json";
const FONTS_NAME: &str = "fonts/";
const LICENSES_NAME: &str = "licenses/";

// What a theme can name without bringing it.
const TAKEN: [&str; 7] = ["text", "display", "roboto", "roboto-condensed", "system", "serif", "mono"];

pub(crate) struct Files {
    pub text: Vec<u8>,
    fonts: Vec<(String, Vec<u8>)>,
    licenses: Vec<(String, Vec<u8>)>,
}

impl Files {
    pub fn read(data: &[u8]) -> Result<Self, Problem> {
        let is_in = |name: &str, folder: &str| name.strip_prefix(folder).is_some_and(is_file_name);
        let files = unpack(data, &Limits { size: PACKAGE, files: PACKAGE_FILES }, |name| match name {
            TEXT_NAME => Some(FILE),
            FONTS_NAME | LICENSES_NAME => Some(0),
            _ if is_in(name, FONTS_NAME) => Some(FONT),
            _ if is_in(name, LICENSES_NAME) => Some(LICENSE),
            _ => None,
        });
        let files =
            files.map_err(|error| Problem::Package { what: error.to_string().chars().take(LABEL).collect() })?;
        let (mut text, mut fonts, mut licenses) = (None, Vec::new(), Vec::new());
        for (name, content) in files {
            if name == TEXT_NAME {
                text = Some(content);
            } else if name.starts_with(FONTS_NAME) {
                fonts.push((name, content));
            } else {
                licenses.push((name, content));
            }
        }
        let text = text.ok_or(Problem::Package { what: format!("it has no {TEXT_NAME}") })?;
        Ok(Self { text, fonts, licenses })
    }
}

struct Job {
    family: usize,
    name: String,
    line: u32,
    data: Vec<u8>,
}

pub(crate) struct Fonts {
    pub fonts: Vec<Font>,
    pub credits: Vec<Credit>,
    pub families: Vec<OwnFamily>,
}

// `files` are the package's, which a single text doesn't have.
pub(crate) fn read_fonts(node: Option<&Node>, files: Option<Files>, faults: &mut Faults) -> Fonts {
    let mut all = Fonts { fonts: Vec::new(), credits: Vec::new(), families: Vec::new() };
    let empty = Node { line: 0, value: Value::Group(Vec::new()) };
    let (group, mut files) = match (node, files) {
        (Some(node), None) => {
            faults.add(node.line, Problem::FontsInText);
            return all;
        }
        (None, None) => return all,
        (node, Some(files)) => (node.unwrap_or(&empty), files),
    };
    let mut reader = Reader::new(&empty, None, faults);
    let mut jobs = Vec::new();
    reader.enter("fonts", group, |reader| {
        // Says so if it isn't a group.
        reader.check_kind(group);
        if group.group().len() > FAMILIES {
            reader.fault(group, Problem::TooManyFonts { most: FAMILIES });
        }
        for (name, node) in group.group() {
            if TAKEN.contains(&&**name) {
                reader.fault(node, Problem::TakenName { says: quoted(name) });
            } else if !is_id(name) {
                reader.fault(node, Problem::Id { says: quoted(name) });
            }
            reader.enter(name, node, |reader| {
                let (credit, family_jobs) = read_family(reader, node, &mut files, all.families.len());
                let mut digest = Sha256::new();
                family_jobs.iter().for_each(|job| digest.update(&job.data));
                let digest: String = digest.finalize().iter().take(8).map(|byte| format!("{byte:02x}")).collect();
                let family = format!("FerrisTube {digest}").into();
                all.families.push(OwnFamily { name: name.clone(), family, weights: Vec::new() });
                all.credits.push(credit);
                jobs.extend(family_jobs);
            });
        }
        if jobs.len() > FONTS {
            reader.fault(group, Problem::TooManyFonts { most: FONTS });
            jobs.clear();
        }
    });
    for (name, _) in files.fonts {
        faults.add_whole(Problem::UnusedFile { name });
    }

    let families = &all.families;
    let build = |job: &Job| {
        let family = families.get(job.family).map(|own| own.family.clone()).unwrap_or_default();
        rebuild(&job.data, &family).map(|font| (family, font))
    };
    let built = scope(|scope| {
        let threads: Vec<_> = jobs.iter().map(|job| scope.spawn(|| build(job))).collect();
        threads.into_iter().map(|thread| thread.join()).collect::<Vec<_>>()
    });
    for (job, built) in jobs.into_iter().zip(built) {
        // Something that the libraries didn't expect ends the thread, and only the font is lost.
        let built = built.unwrap_or(Err(FontFault::Damaged));
        let (family, font) = match built {
            Ok(built) => built,
            Err(fault) => {
                faults.add(job.line, Problem::Font { file: job.name, fault });
                continue;
            }
        };
        let Some(own) = all.families.get_mut(job.family) else { continue };
        if own.weights.contains(&font.weight) {
            faults.add(job.line, Problem::SameWeight { family: own.name.to_string(), weight: font.weight });
        }
        own.weights.push(font.weight);
        all.fonts.push(Font {
            family,
            weight: font.weight,
            data: font.data.into(),
            file: job.name,
            characters: font.characters,
        });
    }
    all
}

fn read_family<'a>(
    reader: &mut Reader<'_, 'a>,
    node: &'a Node,
    files: &mut Files,
    family: usize,
) -> (Credit, Vec<Job>) {
    reader.check_names(node, &["files", "name", "author", "license", "license-file", "website"]);
    let mut text = |name: &'static str| match node.get(name) {
        Some(found) => {
            let text = found.text().unwrap_or_default().to_owned();
            if !is_label(&text) {
                reader.fault(found, Problem::Label { name });
            }
            text
        }
        None => {
            reader.fault(node, Problem::Missing { name: name.to_owned() });
            String::new()
        }
    };
    let (name, author, license, license_file) = (text("name"), text("author"), text("license"), text("license-file"));
    let website = node.get("website").map(|website| (website, website.text().unwrap_or_default().to_owned()));
    if let Some((node, website)) = &website
        && !is_website(website)
    {
        reader.fault(node, Problem::Website { place: format!("{}.website", reader.place()) });
    }
    let found = files.licenses.iter().find(|(known, _)| *known == license_file);
    let license_text = found.and_then(|(_, text)| String::from_utf8(text.clone()).ok());
    if let (Some(node), None) = (node.get("license-file"), &license_text) {
        reader.fault(node, Problem::NoFontFile { name: quoted(&license_file) });
    }
    let license_text = license_text.unwrap_or_default();
    let credit = Credit { name, author, license, license_text, website: website.map(|(_, website)| website) };

    let Some(list) = node.get("files") else {
        reader.fault(node, Problem::Missing { name: "files".to_owned() });
        return (credit, Vec::new());
    };
    let names: Option<Vec<(&str, u32)>> = match &list.value {
        Value::List(list) if !list.is_empty() => list.iter().map(|file| Some((file.text()?, file.line))).collect(),
        _ => None,
    };
    let Some(names) = names else {
        reader.enter("files", list, |reader| reader.wanted(list, Wanted::Files));
        return (credit, Vec::new());
    };
    let mut jobs = Vec::new();
    for (name, line) in names {
        match files.fonts.iter().position(|(known, _)| known == name) {
            Some(index) => {
                let (name, data) = files.fonts.swap_remove(index);
                jobs.push(Job { family, name, line, data });
            }
            None => reader.fault(list, Problem::NoFontFile { name: quoted(name) }),
        }
    }
    (credit, jobs)
}
