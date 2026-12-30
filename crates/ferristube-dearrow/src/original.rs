use std::sync::LazyLock;

use ferristube_extension::capitals::{core, is_loud, letters, shouts};
use regex::{Captures, Regex};

use crate::title::{Format, format_words};

const LONG: usize = 5;

// Short words that are only in capitals to be loud.
const COMMON: [&str; 62] = [
    "all", "and", "any", "are", "bad", "be", "best", "big", "but", "can", "do", "ever", "every", "for", "free", "from",
    "get", "go", "good", "got", "had", "has", "he", "her", "his", "how", "in", "is", "just", "me", "more", "most",
    "my", "new", "no", "not", "now", "of", "off", "on", "one", "only", "our", "out", "real", "she", "so", "that",
    "the", "they", "this", "to", "too", "up", "very", "was", "we", "what", "why", "with", "you", "your",
];

// Signs like (c) and TM, plain arrows and the letters in boxes count as emojis for Unicode, but titles are written
// with them.
static EMOJIS: LazyLock<Regex> = LazyLock::new(|| {
    let emoji = r"[[\p{Extended_Pictographic}\p{Regional_Indicator}]--[©®™‼⁉ℹ↔-↪Ⓜ🅰🅱🅾🅿🆎-🆚]]";
    let pattern = format!(r"\s*(?:{emoji}[\x{{FE0E}}\x{{FE0F}}\x{{200D}}\p{{Emoji_Modifier}}\s]*)+([!?.,:;)]?)");
    Regex::new(&pattern).expect("the pattern is fixed")
});

// Tidies a title that no viewer has rewritten.
pub fn tidy(title: &str, format: Format, removes_emojis: bool) -> String {
    let plain = if removes_emojis { without_emojis(title) } else { title.to_owned() };
    if format == Format::Submitted {
        return plain;
    }
    let words: Vec<_> = plain.split_whitespace().collect();
    let words = quieten(&words);
    format_words(&words.iter().map(String::as_str).collect::<Vec<_>>(), format, false)
}

fn without_emojis(title: &str) -> String {
    let plain = EMOJIS.replace_all(title, |found: &Captures| match &found[1] {
        "" => " ".to_owned(),
        mark => mark.to_owned(),
    });
    let plain = plain.replace("[ ", "[").replace("( ", "(");
    let plain = plain.trim();
    // Some titles are nothing else.
    if plain.chars().any(char::is_alphanumeric) { plain.to_owned() } else { title.to_owned() }
}

fn quieten(words: &[&str]) -> Vec<String> {
    let is_loud_title = shouts(words.iter().copied());
    let is_shouted = |index: usize| {
        let word = words[index];
        if !is_loud(word) {
            return false;
        }
        let is_plainly = |word: &str| is_loud(word) && (letters(word) >= LONG || is_common(word));
        let is_beside = || {
            let before = index.checked_sub(1).and_then(|index| words.get(index));
            before.into_iter().chain(words.get(index + 1)).any(|word| is_plainly(word))
        };
        is_plainly(word) || !is_unpronounceable(word) && (is_loud_title || letters(word) == LONG - 1 && is_beside())
    };
    let quiet = |index| if is_shouted(index) { words[index].to_lowercase() } else { words[index].to_owned() };
    (0..words.len()).map(quiet).collect()
}

fn is_common(word: &str) -> bool {
    COMMON.contains(&&*core(word).to_lowercase())
}

// RTX, BTS, PC.
fn is_unpronounceable(word: &str) -> bool {
    letters(word) < LONG && !core(word).contains(['A', 'E', 'I', 'O', 'U', 'Y'])
}
