use crate::catalog::{Entry, Versions};
use crate::codes::{known_forms, needed_forms, rules};
use crate::letters::{length, scripts, strange_letters, words};
use crate::template::Template;

// A short text needs the most room in other languages.
const SHORT: usize = 20;
const LEAST_ROOM: usize = 16;

const COMPANIES: [&str; 21] = [
    "amazon",
    "binance",
    "bitcoin",
    "crunchyroll",
    "discord",
    "facebook",
    "gmail",
    "google",
    "instagram",
    "mastercard",
    "microsoft",
    "netflix",
    "patreon",
    "paypal",
    "spotify",
    "telegram",
    "tiktok",
    "twitch",
    "twitter",
    "vimeo",
    "whatsapp",
];

// How words for it begin. Everybody knows the English one.
const PASSWORD: [(&str, &[&str]); 30] = [
    ("", &["password", "passcode"]),
    ("ar", &["كلمة المرور", "كلمة السر", "كلمة مرور"]),
    ("bg", &["парол"]),
    ("cs", &["hesl"]),
    ("da", &["adgangskode"]),
    ("de", &["passwort", "passwört", "kennwort", "kennwört"]),
    ("el", &["κωδικ"]),
    ("es", &["contraseñ"]),
    ("fa", &["گذرواژه", "رمز عبور"]),
    ("fi", &["salasan"]),
    ("fr", &["mot de passe", "mots de passe"]),
    ("hi", &["पासवर्ड"]),
    ("hu", &["jelsz"]),
    ("id", &["kata sandi", "sandi"]),
    ("iw", &["סיסמ"]),
    ("ja", &["パスワード", "暗証番号"]),
    ("ko", &["비밀번호"]),
    ("nl", &["wachtwoord"]),
    ("no", &["passord"]),
    ("pl", &["hasł", "haseł"]),
    ("pt", &["senha", "palavra-passe"]),
    ("ro", &["parol"]),
    ("ru", &["парол"]),
    ("sk", &["hesl"]),
    ("sv", &["lösenord"]),
    ("th", &["รหัสผ่าน"]),
    ("tr", &["şifre", "parola"]),
    ("uk", &["парол"]),
    ("vi", &["mật khẩu"]),
    ("zh", &["密码", "密碼"]),
];

// "m.in." is "among others" in Polish, and looks like an address in India.
const ABBREVIATIONS: [&str; 1] = ["m.in"];

// What is wrong with one translated text, each with the name of its version.
pub fn check(entry: &Entry, versions: &Versions, code: &str) -> Vec<String> {
    let rules = match rules(code) {
        Ok(rules) => rules,
        Err(error) => return vec![format!("{error:#}")],
    };
    if scripts(code).is_none() {
        return vec![format!("nobody has written down yet which letters `{code}` has")];
    }
    let mut problems = entry.missing_versions(versions, &needed_forms(&rules), &known_forms(&rules));
    for (version, text) in versions {
        let at = if version.is_empty() { String::new() } else { format!("`{version}` ") };
        problems.extend(check_version(entry, version, text, code).into_iter().map(|problem| format!("{at}{problem}")));
    }
    problems
}

fn check_version(entry: &Entry, version: &str, text: &str, code: &str) -> Vec<String> {
    let template = match Template::read(text) {
        Ok(template) => template,
        Err(problem) => return vec![problem],
    };
    let english: Vec<_> = entry.english.values().filter_map(|text| Template::read(text).ok()).collect();
    let english_words = english.iter().map(Template::words).collect::<Vec<_>>().join(" ");
    let (written, seen) = (template.words(), template.seen());
    let mut problems = entry.places_problems(&template);
    if text.trim() != text || text.is_empty() {
        problems.push("is empty, or begins or ends with a space".to_owned());
    }
    // The one that this version stands for, or else the longest.
    let like = entry.english.get(version).or_else(|| entry.english.values().next_back());
    let lines = like.map_or(0, |like| like.matches('\n').count());
    if text.matches('\n').count() != lines {
        problems.push(format!("doesn't have {} lines like English", lines + 1));
    }
    if written.matches('>').count() > english_words.matches('>').count() || has_entity(&written) {
        problems.push("has signs of HTML".to_owned());
    }
    let known: Vec<_> = addresses(&english_words).collect();
    for address in [addresses(&written).collect::<Vec<_>>(), addresses(&seen).collect()].concat() {
        if !known.contains(&address) {
            problems.push(format!("has \"{address}\", which looks like an address"));
        }
    }
    let longest = english.iter().map(|english| length(&english.seen())).max().unwrap_or_default();
    let most = entry.note.max.unwrap_or(usize::MAX).min(room(longest));
    let letters = length(&seen);
    if letters > most {
        problems.push(format!("has {letters} letters, and may have {most}"));
    }
    problems.extend(strange_letters(&seen, &english_words, code));
    problems.extend(strange_names(entry, &seen, &english_words, code));
    problems.sort();
    problems.dedup();
    problems
}

fn room(english: usize) -> usize {
    if english <= SHORT { (3 * english).max(LEAST_ROOM) } else { (3 * SHORT).max(2 * english) }
}

fn has_entity(text: &str) -> bool {
    text.split('&').skip(1).any(|rest| {
        let name = rest.split(';').next().unwrap_or_default();
        name.len() < rest.len()
            && !name.is_empty()
            && name.bytes().all(|sign| sign.is_ascii_alphanumeric() || sign == b'#')
    })
}

// Everything that a person could take for an address and type in, also without "https". Browsers take all of these dots
// for the same.
fn addresses(text: &str) -> impl Iterator<Item = String> {
    let chunks = text.split(|letter: char| {
        !letter.is_alphanumeric()
            && !matches!(letter, '.' | '．' | '․' | '。' | '｡' | '-' | '_' | ':' | '/' | '@' | '%')
    });
    chunks.flat_map(|chunk| {
        let chunk = chunk.to_lowercase().replace(['．', '․', '｡'], ".");
        // A Japanese sentence ends with this one, and the next begins right behind it.
        let is_latin = |part: &str| part.ends_with(|last: char| last.is_ascii_alphanumeric());
        let chunk = match chunk.split_once('。') {
            Some((before, after))
                if is_latin(before) && after.starts_with(|next: char| next.is_ascii_alphanumeric()) =>
            {
                chunk.replace('。', ".")
            }
            _ => chunk.replace('。', " "),
        };
        let parts = chunk.split(' ').map(|part| part.trim_matches(['.', ':', '-', '/', '_', '%']));
        parts.filter(|part| is_address(part)).map(str::to_owned).collect::<Vec<_>>()
    })
}

fn is_address(chunk: &str) -> bool {
    if chunk.contains("://") || chunk.starts_with("www.") || chunk.contains('@') {
        return true;
    }
    let host = chunk.split(['/', ':']).next().unwrap_or_default();
    if ABBREVIATIONS.contains(&host) {
        return false;
    }
    let labels: Vec<_> = host.split('.').collect();
    let Some(last) = labels.last().filter(|_| labels.len() > 1) else { return false };
    if labels.iter().any(|label| label.is_empty()) {
        return false;
    }
    let is_number = |label: &&str| label.bytes().all(|digit| digit.is_ascii_digit());
    let is_ip = labels.len() == 4 && labels.iter().all(is_number);
    // The last part of an address in other letters can also be written like "xn--p1ai".
    let is_ending = last.starts_with("xn--") || (last.chars().count() > 1 && last.chars().all(char::is_alphabetic));
    is_ip || is_ending
}

// A program can't tell whether a sentence lies, but it can tell that somebody is named who has no business there.
fn strange_names(entry: &Entry, text: &str, english: &str, code: &str) -> Vec<String> {
    let (text, english) = (text.to_lowercase(), english.to_lowercase());
    let may_say = |name: &str| entry.note.may_say.iter().any(|known| known.to_lowercase() == name);
    let mut problems = Vec::new();
    for company in COMPANIES {
        if text.contains(company) && !english.contains(company) && !may_say(company) {
            problems.push(format!("names \"{company}\", and English doesn't"));
        }
    }
    let speaks_of_it = ["password", "passcode"].iter().any(|word| english.contains(word)) || may_say("password");
    if !speaks_of_it {
        let language = code.split('-').next().unwrap_or(code);
        // "Desenhar" has the Portuguese word in it and means "to draw".
        let begins =
            |stem: &str| match stem.contains(' ') || matches!(language, "ar" | "ja" | "ko" | "th" | "zh" | "iw") {
                true => text.contains(stem),
                false => words(&text).any(|word| word.starts_with(stem)) || (stem.contains('-') && text.contains(stem)),
            };
        let stems = PASSWORD.iter().filter(|(known, _)| known.is_empty() || *known == language);
        if let Some(stem) = stems.flat_map(|(_, stems)| *stems).find(|stem| begins(stem)) {
            problems.push(format!("speaks of a password (\"{stem}\"), and English doesn't"));
        }
    }
    problems
}
