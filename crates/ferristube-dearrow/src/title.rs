#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Submitted,
    Sentence,
    Title,
}

const SMALL_WORDS: [&str; 24] = [
    "a", "an", "and", "as", "at", "but", "by", "feat.", "for", "from", "ft.", "in", "into", "nor", "of", "on", "or",
    "over", "the", "to", "vs", "vs.", "via", "with",
];

const ABBREVIATIONS: [&str; 9] = ["vs.", "mr.", "mrs.", "ms.", "dr.", "st.", "ft.", "feat.", "no."];

// For a title from a submission. Submitters put a `>` before a word whose capitals have to stay.
pub fn format(title: &str, format: Format) -> String {
    format_words(&title.split_whitespace().collect::<Vec<_>>(), format, true)
}

pub fn format_words(words: &[&str], format: Format, has_marks: bool) -> String {
    let is_title_case = is_title_case(words);
    let mut formatted = String::new();
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            formatted.push(' ');
        }
        if let Some(kept) = word.strip_prefix('>').filter(|kept| has_marks && !kept.is_empty()) {
            formatted.push_str(kept);
            continue;
        }
        if word.starts_with(['#', '@']) {
            formatted.push_str(word);
            continue;
        }
        let is_first = index == 0 || ends_sentence(words[index - 1]);
        match format {
            Format::Submitted => formatted.push_str(word),
            Format::Sentence => push_for_sentence(&mut formatted, word, is_first, is_title_case),
            Format::Title => {
                let is_last = index + 1 == words.len() || ends_sentence(word);
                push_for_title(&mut formatted, word, is_first || is_last);
            }
        }
    }
    formatted
}

// In a title where every word has a capital, a capital says nothing about the word.
fn push_for_sentence(formatted: &mut String, word: &str, is_first: bool, is_title_case: bool) {
    let is_name = starts_with_capital(word) && !is_title_case;
    if is_name || has_own_capitals(word) || is_letter_name(word) {
        formatted.push_str(word);
    } else if is_first || is_i(word) {
        push_capitalized(formatted, word);
    } else {
        formatted.extend(word.chars().flat_map(char::to_lowercase));
    }
}

fn push_for_title(formatted: &mut String, word: &str, is_edge: bool) {
    if has_own_capitals(word) {
        formatted.push_str(word);
    } else if !is_edge && is_small(word) {
        formatted.extend(word.chars().flat_map(char::to_lowercase));
    } else {
        for part in word.split_inclusive(['-', '/']) {
            push_capitalized(formatted, part);
        }
    }
}

// "3rd" has no letter to capitalize.
fn push_capitalized(formatted: &mut String, word: &str) {
    let mut characters = word.chars();
    for character in characters.by_ref() {
        if character.is_alphanumeric() {
            formatted.extend(character.to_uppercase());
            break;
        }
        formatted.push(character);
    }
    formatted.push_str(characters.as_str());
}

// NASA, YouTube, iPhone, USB-C.
fn has_own_capitals(word: &str) -> bool {
    let mut letters =
        word.split(['-', '/']).flat_map(|part| part.chars().filter(|letter| letter.is_alphabetic()).skip(1));
    letters.any(char::is_uppercase)
}

// The "B" of "Plan B".
fn is_letter_name(word: &str) -> bool {
    let mut letters = word.chars().filter(|letter| letter.is_alphanumeric());
    letters.next().is_some_and(|letter| letter.is_uppercase() && letter != 'A') && letters.next().is_none()
}

fn is_i(word: &str) -> bool {
    let mut characters = word.chars().skip_while(|character| !character.is_alphanumeric());
    matches!(characters.next(), Some('i' | 'I'))
        && characters.next().is_none_or(|next| !next.is_alphanumeric() && next != '.' && next != '/' && next != '-')
}

fn is_small(word: &str) -> bool {
    SMALL_WORDS.iter().any(|small| small.eq_ignore_ascii_case(word))
}

fn starts_with_capital(word: &str) -> bool {
    word.chars().find(|character| character.is_alphanumeric()).is_some_and(char::is_uppercase)
}

fn is_title_case(words: &[&str]) -> bool {
    let is_lowercase =
        |word: &&str| word.chars().count() > 3 && word.starts_with(char::is_lowercase) && !is_small(word);
    words.iter().any(|word| starts_with_capital(word)) && !words.iter().skip(1).any(is_lowercase)
}

fn ends_sentence(word: &str) -> bool {
    let is_abbreviation = || {
        ABBREVIATIONS.iter().any(|abbreviation| abbreviation.eq_ignore_ascii_case(word))
            || word.trim_end_matches('.').contains('.')
    };
    matches!(word, "-" | "–" | "—" | "|" | "~") || word.ends_with([':', '?', '!', '.', ']']) && !is_abbreviation()
}
