use caseless::Caseless;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

// Finds words and phrases in titles, whatever their case or script.
#[derive(Debug, Default, PartialEq)]
pub struct Words {
    phrases: Vec<Phrase>,
}

#[derive(Debug, PartialEq)]
struct Phrase {
    parts: Vec<String>,
    // Punctuation in a title only counts for a phrase that has some itself, like "C++" or "#shorts".
    has_signs: bool,
}

impl Words {
    pub fn new<'a>(texts: impl Iterator<Item = &'a str>) -> Self {
        let phrases = texts.map(|text| {
            let text = fold(text);
            let parts: Vec<_> = parts(&text).map(str::to_owned).collect();
            Phrase { has_signs: !parts.iter().all(|part| is_word(part)), parts }
        });
        Self { phrases: phrases.filter(|phrase| !phrase.parts.is_empty()).collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.phrases.is_empty()
    }

    pub fn are_in(&self, title: &str) -> bool {
        if self.is_empty() {
            return false;
        }
        let title = fold(title);
        let parts: Vec<_> = parts(&title).collect();
        let words: Vec<_> = parts.iter().copied().filter(|part| is_word(part)).collect();
        self.phrases.iter().any(|phrase| {
            let title = if phrase.has_signs { &parts } else { &words };
            title.windows(phrase.parts.len()).any(|part| part == phrase.parts)
        })
    }
}

// Makes the same letters equal, however they were typed.
pub fn fold(text: &str) -> String {
    let text = text.chars().map(|letter| match letter {
        '’' | '‘' | 'ʼ' => '\'',
        // Would become a part of the word before it.
        '™' | '℠' => ' ',
        letter => letter,
    });
    text.nfkc().default_case_fold().nfkc().collect()
}

fn parts(text: &str) -> impl Iterator<Item = &str> {
    text.split_word_bounds().filter(|part| !part.trim().is_empty())
}

fn is_word(part: &str) -> bool {
    part.contains(char::is_alphanumeric)
}
