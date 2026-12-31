use std::ops::Range;

use unicode_normalization::char::decompose_compatible;

// What someone looks for in any text, whatever the case and the accents. Looking for it never allocates.
#[derive(Debug, PartialEq, Eq)]
pub struct Needle {
    letters: Vec<char>,
}

impl Needle {
    // Nothing if there is no letter in it.
    pub fn new(text: &str) -> Option<Self> {
        let mut letters = Vec::with_capacity(text.len());
        text.chars().for_each(|letter| fold(letter, |letter| letters.push(letter)));
        letters.iter().any(|letter| *letter != ' ').then_some(Self { letters })
    }

    // The places in the text, one after the other. None of them overlap.
    pub fn find_in<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        let mut from = 0;
        std::iter::from_fn(move || {
            let found = self.next_in(text, from)?;
            from = found.end;
            Some(found)
        })
    }

    pub fn is_in(&self, text: &str) -> bool {
        self.next_in(text, 0).is_some()
    }

    fn next_in(&self, text: &str, from: usize) -> Option<Range<usize>> {
        let first = *self.letters.first()?;
        text.get(from..)?.char_indices().find_map(|(at, letter)| {
            // Most letters are none that anything has to be looked up for.
            if letter.is_ascii() && folded(letter) != first {
                return None;
            }
            let start = from + at;
            self.fits(&text[start..]).map(|length| start..start + length)
        })
    }

    // How long it is, if the text begins with it.
    fn fits(&self, text: &str) -> Option<usize> {
        let mut wanted = self.letters.iter();
        let mut next = wanted.next();
        for (at, letter) in text.char_indices() {
            let (mut fits, mut is_silent, was_found) = (true, true, next.is_none());
            fold(letter, |letter| {
                is_silent = false;
                if let Some(expected) = next {
                    fits &= *expected == letter;
                    next = wanted.next();
                }
            });
            // An accent that is a character of its own belongs to the letter before it.
            if was_found && !is_silent {
                return Some(at);
            }
            if !fits || (at == 0 && is_silent) {
                return None;
            }
        }
        next.is_none().then_some(text.len())
    }
}

fn folded(letter: char) -> char {
    if letter.is_ascii_whitespace() { ' ' } else { letter.to_ascii_lowercase() }
}

// Letters that look the same become the same. Accents and what nobody can see become nothing.
fn fold(letter: char, mut each: impl FnMut(char)) {
    if letter.is_ascii() {
        return each(folded(letter));
    }
    let known = match letter {
        '’' | '‘' | 'ʼ' | '′' | '‛' => "'",
        '“' | '”' | '„' | '«' | '»' | '″' => "\"",
        '‐' | '‑' | '‒' | '–' | '—' | '−' => "-",
        'ß' | 'ẞ' => "ss",
        'æ' | 'Æ' => "ae",
        'œ' | 'Œ' => "oe",
        'ø' | 'Ø' => "o",
        'ł' | 'Ł' => "l",
        'đ' | 'Đ' => "d",
        'ı' => "i",
        'ς' => "σ",
        '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' => return,
        _ if is_accent(letter) => return,
        _ => {
            return decompose_compatible(letter, |part| {
                if part.is_whitespace() {
                    each(' ');
                } else if !is_accent(part) {
                    part.to_lowercase().filter(|part| !is_accent(*part)).for_each(&mut each);
                }
            });
        }
    };
    known.chars().for_each(each);
}

// Only what is written above or below a letter and may as well be left out. In other scripts, such marks are vowels.
fn is_accent(letter: char) -> bool {
    matches!(letter,
        '\u{300}'..='\u{36f}'
        | '\u{591}'..='\u{5bd}' | '\u{5bf}' | '\u{5c1}'..='\u{5c2}' | '\u{5c4}'..='\u{5c5}' | '\u{5c7}'
        | '\u{64b}'..='\u{65f}' | '\u{670}'
        | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{fe20}'..='\u{fe2f}')
}
