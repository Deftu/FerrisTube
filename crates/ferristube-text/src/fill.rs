use std::ops::Range;

use crate::Text;
use crate::language::{OTHER, active, english_form, is_right_to_left, own};

const FORMS: u16 = OTHER + 1;
const ISOLATE: char = '\u{2068}';
const END_ISOLATE: char = '\u{2069}';

// How many there are of something, which decides on the form of the sentence.
#[derive(Clone, Debug)]
pub struct Count {
    number: u64,
    shown: Option<String>,
}

impl Count {
    // For a number that is written in another way, like "3.6K".
    pub fn shown(number: u64, text: impl Into<String>) -> Self {
        Self { number, shown: Some(text.into()) }
    }
}

impl From<u64> for Count {
    fn from(number: u64) -> Self {
        Self { number, shown: None }
    }
}

impl From<u32> for Count {
    fn from(number: u32) -> Self {
        u64::from(number).into()
    }
}

impl From<usize> for Count {
    fn from(number: usize) -> Self {
        u64::try_from(number).unwrap_or(u64::MAX).into()
    }
}

pub(crate) fn filled(first: u16, variant: usize, values: &[&str], links: &mut [Range<usize>]) -> String {
    let at = first + u16::try_from(variant).unwrap_or_default();
    fill(own(at), at, values, links)
}

pub(crate) fn counted(
    first: u16,
    variant: usize,
    count: &Count,
    values: &[&str],
    links: &mut [Range<usize>],
) -> String {
    let first = first + FORMS * u16::try_from(variant).unwrap_or_default();
    // An English sentence needs the English form, also if it only steps in.
    let form = match active().filter(|language| language.has(first + OTHER)) {
        Some(language) => language.form(count.number),
        None => english_form(count.number),
    };
    let number = count.shown.clone().unwrap_or_else(|| count.number.to_string());
    let values: Vec<_> = [&*number].into_iter().chain(values.iter().copied()).collect();
    fill(own(first + form), first + form, &values, links)
}

// The build has put single signs in the places of names: 1 to 8 for a value, 0x10 to 0x17 and 0x18 to 0x1f for where a
// link begins and ends.
fn fill(own: Option<&str>, at: u16, values: &[&str], links: &mut [Range<usize>]) -> String {
    let is_turned = own.is_some() && is_right_to_left();
    let text = own.unwrap_or_else(|| Text(at).english());
    let mut made = String::with_capacity(text.len() + values.iter().map(|value| value.len()).sum::<usize>() + 8);
    let mut rest = text;
    while let Some(place) = rest.find(|sign: char| sign < ' ' && sign != '\n') {
        made.push_str(&rest[..place]);
        let sign = usize::from(rest.as_bytes()[place]);
        rest = &rest[place + 1..];
        match sign {
            1..=8 => push_value(&mut made, values.get(sign - 1).copied().unwrap_or_default(), is_turned),
            0x10..=0x17 => {
                if let Some(link) = links.get_mut(sign - 0x10) {
                    *link = made.len()..made.len();
                }
            }
            0x18..=0x1f => {
                if let Some(link) = links.get_mut(sign - 0x18) {
                    link.end = made.len();
                }
            }
            _ => {}
        }
    }
    made.push_str(rest);
    made
}

// The name of a video or a person can run in the other direction than the sentence. Marks that nobody sees keep it from
// turning what is around it. Without such a name, the text has none.
fn push_value(text: &mut String, value: &str, is_turned: bool) {
    let could_turn = |letter: char| if is_turned { letter.is_alphabetic() } else { runs_from_right(letter) };
    if (value.is_ascii() && !is_turned) || !value.chars().any(could_turn) {
        text.push_str(value);
        return;
    }
    text.push(ISOLATE);
    text.extend(value.chars().filter(|letter| !matches!(letter, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')));
    text.push(END_ISOLATE);
}

fn runs_from_right(letter: char) -> bool {
    matches!(
        letter,
        '\u{590}'..='\u{8ff}' | '\u{200f}' | '\u{202b}' | '\u{202e}' | '\u{2067}' | '\u{fb1d}'..='\u{fdff}'
            | '\u{fe70}'..='\u{feff}' | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}'
    )
}
