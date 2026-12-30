use std::cell::RefCell;

use crate::ferristube::extension::types::{Card, Look, Part, Progress};
use crate::ferristube::extension::{cards, log, playing};

// How much one event may do. Choose it so that a step takes a few milliseconds.
const STEP: usize = 5;

#[derive(Default)]
struct Work {
    captions: Option<Vec<playing::Caption>>,
    done: usize,
    words: usize,
}

thread_local! {
    static WORK: RefCell<Work> = RefCell::default();
}

pub fn begin() {
    WORK.take();
}

// Call it for `playing-changed` and `position-changed`. It does one step each time.
pub fn go_on() {
    WORK.with_borrow_mut(|work| {
        if work.captions.is_none() {
            work.captions = playing::captions();
        }
        let Some(captions) = &work.captions else { return };
        if work.done == captions.len() {
            return;
        }
        let end = (work.done + STEP).min(captions.len());
        work.words += captions[work.done..end].iter().map(|it| it.text.split_whitespace().count()).sum::<usize>();
        work.done = end;

        let label = format!("{} words so far", work.words);
        let value = Some(end as f64 / captions.len() as f64);
        let looks = vec![Look::Beside(vec![Part::Progress(Progress { label, value })])];
        let card = Card { id: "words".to_owned(), title: "Counting words".to_owned(), looks };
        if let Err(refusal) = cards::show(&card) {
            log::write(&format!("The count wasn't shown: {refusal:?}"));
        }
    });
}
