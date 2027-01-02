// Whether a character could make text look like something else: control characters, and the ones that turn the
// direction of what follows.
fn is_unsafe(character: char) -> bool {
    character.is_control() && character != '\n'
        || matches!(character, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

pub fn is_plain(text: &str) -> bool {
    !text.contains(is_unsafe)
}

pub fn clean(text: &mut String) {
    if !is_plain(text) {
        text.retain(|character| !is_unsafe(character));
    }
}

pub fn is_longer(text: &str, most: usize) -> bool {
    text.len() > most && text.chars().count() > most
}
