const SHORTEST: usize = 6;
const LONGEST: usize = 20;

// What the YouTube app on a TV shows under "Link with TV code".
#[derive(Clone, PartialEq, Eq)]
pub struct TvCode(String);

impl TvCode {
    // People type it with spaces or dashes, as the TV shows it.
    pub fn parse(text: &str) -> Option<Self> {
        let is_gap = |letter: char| letter.is_whitespace() || matches!(letter, '-' | '\u{2010}'..='\u{2015}');
        let digits: String = text.chars().filter(|&letter| !is_gap(letter)).collect();
        let is_code = (SHORTEST..=LONGEST).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit());
        is_code.then_some(Self(digits))
    }

    pub(crate) fn digits(&self) -> &str {
        &self.0
    }
}
