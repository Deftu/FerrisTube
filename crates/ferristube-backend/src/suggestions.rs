use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use gpui::SharedString;

// Without a key pressed, before anyone is asked.
pub const TYPING_PAUSE: Duration = Duration::from_millis(120);
const MAX_KNOWN: usize = 32;

// What a search field offers while someone types.
pub struct Suggestion {
    pub text: SharedString,
    // Both parts of `text`: what was already typed, and the rest.
    pub typed: SharedString,
    pub added: SharedString,
    // Someone searched for it here before.
    pub is_past: bool,
}

impl Suggestion {
    // What was searched for before, and then what others search for.
    pub fn list(query: &str, past: &[SharedString], others: &[SharedString]) -> Rc<[Self]> {
        let is_new = |text: &&SharedString| !past.contains(text);
        let others = others.iter().filter(is_new).map(|text| Self::new(text.clone(), query, false));
        past.iter().map(|text| Self::new(text.clone(), query, true)).chain(others).collect()
    }

    fn new(text: SharedString, query: &str, is_past: bool) -> Self {
        let mut query = query.chars().flat_map(char::to_lowercase);
        let same =
            text.chars().take_while(|letter| query.next().is_some_and(|typed| letter.to_lowercase().eq([typed])));
        let (typed, added) = text.split_at(same.map(char::len_utf8).sum());
        let (typed, added) = (typed.to_owned().into(), added.to_owned().into());
        Self { typed, added, text, is_past }
    }
}

// Answers for earlier texts, the oldest first.
#[derive(Default)]
pub struct KnownSuggestions(VecDeque<(SharedString, Rc<[SharedString]>)>);

impl KnownSuggestions {
    pub fn get(&self, query: &str) -> Option<Rc<[SharedString]>> {
        self.0.iter().find(|(text, _)| text == query).map(|(_, known)| known.clone())
    }

    pub fn keep(&mut self, query: SharedString, answer: Rc<[SharedString]>) {
        if self.0.len() == MAX_KNOWN {
            self.0.pop_front();
        }
        self.0.push_back((query, answer));
    }
}
