use crate::catalog::{Catalog, Entry};
use crate::codes::{FORMS, OTHER, rules};
use crate::pack::encode;
use crate::template::{Part, Template};

pub const LONG: &str = "en-XA";
pub const TURNED: &str = "ar-XB";

const ACCENTS: [&str; 2] = ["åƀçđéƒĝĥîĵķļɱñöþǫŕšţûṽŵẋýž", "ÅƁÇĐÉƑĜĤÎĴĶĻṀÑÖÞǪŔŠŢÛṼŴẊÝŽ"];
const ARABIC: &str = "ابكدهفجحيقكلمنوبقرستوفوخيز";
const NUMBERS: [&str; 10] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];

// English as it would look in a language with long words. Brackets show where a text begins and ends, so that a missing
// one means that it's cut off.
fn long(text: &str) -> Result<String, String> {
    let template = Template::read(text)?;
    let length = template.words().chars().count();
    let more = if length <= 20 { length } else { length / 3 };
    let mut tail = String::new();
    for number in NUMBERS.iter().cycle() {
        if tail.len() >= more {
            break;
        }
        tail.push(' ');
        tail.push_str(number);
    }
    Ok(format!(
        "[{}{tail}]",
        turn(&template, |letter| {
            let at = place_in_alphabet(letter)?;
            ACCENTS[usize::from(letter.is_ascii_uppercase())].chars().nth(at)
        })
    ))
}

// The same from right to left, with a word for each plural form.
fn turned(text: &str, form: Option<usize>) -> Result<String, String> {
    let arabic = |letter: char| ARABIC.chars().nth(place_in_alphabet(letter)?);
    let form = form.map(|form| format!(" {}", FORMS[form].chars().filter_map(arabic).collect::<String>()));
    Ok(format!("[{}{}]", turn(&Template::read(text)?, arabic), form.unwrap_or_default()))
}

fn place_in_alphabet(letter: char) -> Option<usize> {
    let at = u32::from(letter.to_ascii_lowercase()).checked_sub(u32::from('a'))?;
    usize::try_from(at).ok().filter(|at| *at < 26)
}

fn turn(template: &Template, letter: impl Fn(char) -> Option<char>) -> String {
    let parts = template.0.iter().map(|part| match part {
        Part::Words(words) => words.chars().map(|sign| letter(sign).unwrap_or(sign)).collect(),
        Part::Place(name) => format!("{{{name}}}"),
        Part::Open(name) => format!("<{name}>"),
        Part::Close(name) => format!("</{name}>"),
    });
    parts.collect()
}

pub fn make(catalog: &Catalog, code: &str) -> Result<Vec<Option<String>>, String> {
    let mut slots = Vec::with_capacity(catalog.size);
    for entry in &catalog.entries {
        for (at, text) in english(entry).iter().enumerate() {
            let form = entry.has_count.then_some(at % entry.forms());
            // Arabic has a text for each form, and English only says which of its two it is.
            let text = match (code, form) {
                (TURNED, Some(_)) => &english(entry)[at - at % entry.forms() + OTHER],
                _ => text,
            };
            let made = if code == TURNED { turned(text, form)? } else { long(text)? };
            slots.push(Some(encode(entry, &made)?));
        }
    }
    Ok(slots)
}

// Every version of an English text, without one that is missing.
pub fn english(entry: &Entry) -> Vec<String> {
    let rules = rules("en");
    let slots = rules.map(|rules| entry.fill(&entry.english, &rules)).unwrap_or_default();
    slots.into_iter().map(Option::unwrap_or_default).collect()
}
