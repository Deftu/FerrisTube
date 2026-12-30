// Left alone in capitals, even in a title that shouts.
const ABBREVIATIONS: [&str; 38] = [
    "ai", "amd", "api", "asmr", "bbc", "ceo", "cia", "cpu", "diy", "dna", "eu", "faq", "fbi", "gpu", "gta", "hdmi",
    "hdr", "hiv", "ibm", "ios", "iq", "nasa", "nato", "ok", "oled", "os", "pov", "ps", "rgb", "suv", "uae", "ufc",
    "ufo", "uk", "un", "usa", "usb", "wifi",
];

// Whether more than half of a title's words are in capitals.
pub fn shouts<'a>(words: impl Iterator<Item = &'a str>) -> bool {
    let (mut all, mut loud) = (0, 0);
    for word in words.filter(|word| word.contains(char::is_alphabetic)) {
        all += 1;
        loud += usize::from(is_loud(word));
    }
    2 * loud > all
}

// Only capitals, and nothing that stands for a name: "INSANE!", but not "RTX5090", "U.S." or "NASA".
pub fn is_loud(word: &str) -> bool {
    let core = core(word);
    let is_capital = |letter: char| letter.is_uppercase() || !letter.is_alphanumeric() && letter != '.';
    letters(word) >= 2 && core.chars().all(is_capital) && !is_abbreviation(core)
}

fn is_abbreviation(core: &str) -> bool {
    let first = core.split(['-', '/', '\'', '’']).next().unwrap_or(core).to_lowercase();
    ABBREVIATIONS.contains(&&*first)
}

pub fn core(word: &str) -> &str {
    word.trim_matches(|character: char| !character.is_alphanumeric())
}

pub fn letters(word: &str) -> usize {
    word.chars().filter(|character| character.is_alphabetic()).count()
}
