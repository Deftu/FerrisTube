use unicode_script::{Script, UnicodeScript};

use Script::{
    Arabic, Armenian, Bengali, Bopomofo, Cyrillic, Devanagari, Ethiopic, Georgian, Greek, Gujarati, Gurmukhi, Han,
    Hangul, Hebrew, Hiragana, Kannada, Katakana, Khmer, Lao, Latin, Malayalam, Myanmar, Oriya, Sinhala, Tamil, Telugu,
    Thai,
};

// Besides Latin ones, which names of products have everywhere. Nothing for a language that nobody has looked at yet.
pub fn scripts(code: &str) -> Option<&'static [Script]> {
    let language = code.split('-').next()?;
    Some(match language {
        "sr" if code == "sr-Latn" => &[],
        "en" | "af" | "az" | "bs" | "ca" | "cs" | "da" | "de" | "es" | "et" | "eu" | "fi" | "fil" | "fr" | "gl"
        | "hr" | "hu" | "id" | "is" | "it" | "lt" | "lv" | "ms" | "nl" | "no" | "pl" | "pt" | "ro" | "sk" | "sl"
        | "sq" | "sv" | "sw" | "tr" | "uz" | "vi" | "zu" => &[],
        "be" | "bg" | "kk" | "ky" | "mk" | "mn" | "ru" | "sr" | "uk" => &[Cyrillic],
        "ar" | "fa" | "ur" => &[Arabic],
        "iw" => &[Hebrew],
        "el" => &[Greek],
        "hy" => &[Armenian],
        "ka" => &[Georgian],
        "hi" | "mr" | "ne" => &[Devanagari],
        "as" | "bn" => &[Bengali],
        "gu" => &[Gujarati],
        "pa" => &[Gurmukhi],
        "or" => &[Oriya],
        "ta" => &[Tamil],
        "te" => &[Telugu],
        "kn" => &[Kannada],
        "ml" => &[Malayalam],
        "si" => &[Sinhala],
        "th" => &[Thai],
        "lo" => &[Lao],
        "km" => &[Khmer],
        "my" => &[Myanmar],
        "am" => &[Ethiopic],
        "ko" => &[Hangul, Han],
        "ja" => &[Han, Hiragana, Katakana],
        "zh" => &[Han, Bopomofo],
        _ => return None,
    })
}

pub fn is_right_to_left(code: &str) -> bool {
    matches!(code.split('-').next(), Some("ar" | "fa" | "iw" | "ur"))
}

// Persian, Urdu and the languages of India and its neighbours can't be written without them.
fn needs_joiners(code: &str) -> bool {
    let language = code.split('-').next().unwrap_or(code);
    matches!(
        language,
        "fa" | "ur" | "hi" | "mr" | "ne" | "as" | "bn" | "gu" | "pa" | "or" | "ta" | "te" | "kn" | "ml" | "si"
    )
}

// Nobody sees them, or they turn the text around.
pub fn is_hidden(letter: char, code: &str) -> bool {
    match letter {
        '\n' => false,
        '\u{200c}' | '\u{200d}' => !needs_joiners(code),
        // French has them before some signs.
        '\u{a0}' | '\u{202f}' => false,
        letter if letter.is_control() => true,
        letter if letter.is_whitespace() => letter != ' ' && letter != '\u{3000}',
        _ => matches!(
            letter,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{e000}'..='\u{f8ff}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{ffff}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{10ffff}'
        ),
    }
}

// Latin letters in disguise: round, bold or wide ones, and those of phonetic alphabets.
fn is_disguised(letter: char, code: &str) -> bool {
    matches!(
        letter,
        '\u{2460}'..='\u{24ff}' | '\u{ff21}'..='\u{ff3a}' | '\u{ff41}'..='\u{ff5a}' | '\u{1d400}'..='\u{1d7ff}'
            | '\u{1f100}'..='\u{1f1ff}' | '\u{1d00}'..='\u{1dbf}' | '\u{250}'..='\u{2af}'
    ) && !(letter == 'ə' && code == "az")
}

// What sits on a letter without being one. It belongs to the word, and takes no room of its own.
pub fn is_mark(letter: char) -> bool {
    !letter.is_ascii()
        && !letter.is_alphanumeric()
        && !letter.is_whitespace()
        && !matches!(letter.script(), Script::Common | Script::Unknown)
}

// More marks on one letter than any language has would reach into the lines around it.
const MOST_MARKS: usize = 3;

// What is wrong with the letters of a translation. `english` may have some that no rule allows.
pub fn strange_letters(text: &str, english: &str, code: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let own = scripts(code).unwrap_or_default();
    let (mut marks, mut has_reported_marks) = (0, false);
    for letter in text.chars() {
        marks = if letter.script() == Script::Inherited { marks + 1 } else { 0 };
        if marks > MOST_MARKS && !has_reported_marks {
            has_reported_marks = true;
            problems.push("has too many marks on one letter".to_owned());
        }
        if english.contains(letter) {
            continue;
        }
        let sign = || format!("U+{:04X}", u32::from(letter));
        if is_hidden(letter, code) {
            problems.push(format!("has the hidden sign {}", sign()));
        } else if is_disguised(letter, code) {
            problems.push(format!("has {letter} ({}), which only looks like another letter", sign()));
        } else if letter.is_alphabetic() || is_mark(letter) || letter.script() == Script::Unknown {
            let script = letter.script();
            let is_own = match script {
                Latin | Script::Inherited => true,
                Script::Common => {
                    let extension = letter.script_extension();
                    extension.is_common() || own.iter().any(|script| extension.contains_script(*script))
                }
                script => own.contains(&script),
            };
            if !is_own {
                problems.push(format!("has {letter} ({}), a letter of {}", sign(), script.full_name()));
            }
        }
    }
    for word in words(text) {
        let has = |wanted: &[Script]| word.chars().any(|letter| wanted.contains(&letter.script()));
        // These have letters that look the same. Others don't, and Japanese or Arabic put a name right beside a word.
        if has(&[Latin]) && has(&[Cyrillic, Greek, Armenian]) {
            problems.push(format!("has letters of two alphabets in \"{word}\""));
        }
    }
    problems.dedup();
    problems
}

pub fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|letter: char| !letter.is_alphabetic() && !is_mark(letter)).filter(|word| !word.is_empty())
}

pub fn length(text: &str) -> usize {
    text.chars().filter(|letter| !is_mark(*letter) && letter.script() != Script::Inherited).count()
}
