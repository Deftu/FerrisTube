use std::cell::Cell;

use ferristube_innertube::{Poll, PollChoice, PollShare};
use gpui::SharedString;

// The answers of a poll or a quiz, and which one this person has picked.
pub struct Ballot {
    pub choices: Vec<Choice>,
    pub votes: Option<SharedString>,
    pub is_quiz: bool,
    pub chosen: Cell<Option<usize>>,
}

pub struct Choice {
    pub text: SharedString,
    pub picture: Option<SharedString>,
    is_right: bool,
    explanation: Option<SharedString>,
    share: Share,
    share_with_yours: Share,
    choose: Option<String>,
    take_back: Option<String>,
}

pub struct Share {
    pub ratio: f32,
    pub label: Option<SharedString>,
}

impl From<PollShare> for Share {
    fn from(share: PollShare) -> Self {
        Self { ratio: share.ratio, label: share.label.map(Into::into) }
    }
}

impl From<PollChoice> for Choice {
    fn from(choice: PollChoice) -> Self {
        Self {
            text: choice.text.into(),
            picture: choice.picture.map(Into::into),
            is_right: choice.is_right,
            explanation: choice.explanation.map(Into::into),
            share: choice.share.into(),
            share_with_yours: choice.share_with_yours.into(),
            choose: choice.choose,
            take_back: choice.take_back,
        }
    }
}

impl From<Poll> for Ballot {
    fn from(poll: Poll) -> Self {
        let chosen = poll.choices.iter().position(|choice| choice.is_chosen);
        Self {
            choices: poll.choices.into_iter().map(Into::into).collect(),
            votes: poll.votes.map(Into::into),
            is_quiz: poll.is_quiz,
            chosen: Cell::new(chosen),
        }
    }
}

impl Ballot {
    // An answer to a quiz stays.
    pub fn is_settled(&self) -> bool {
        self.is_quiz && self.chosen.get().is_some()
    }

    // What to tell YouTube, and what is picked then.
    pub fn vote(&self, index: usize) -> Option<(String, Option<usize>)> {
        let choice = self.choices.get(index)?;
        if self.chosen.get() == Some(index) {
            Some((choice.take_back.clone()?, None))
        } else {
            Some((choice.choose.clone()?, Some(index)))
        }
    }

    // Nobody sees how the others voted before they have.
    pub fn share(&self, index: usize) -> Option<&Share> {
        let (chosen, choice) = (self.chosen.get()?, self.choices.get(index)?);
        Some(if chosen == index { &choice.share_with_yours } else { &choice.share })
    }

    // Whether it was the right answer, once a quiz has one.
    pub fn verdict(&self, index: usize) -> Option<bool> {
        self.is_settled().then(|| self.choices.get(index).is_some_and(|choice| choice.is_right))
    }

    // Of the answer, once a quiz has one.
    pub fn explanation(&self) -> Option<SharedString> {
        let chosen = self.chosen.get().filter(|_| self.is_quiz)?;
        let explained = self.choices.get(chosen)?.explanation.clone();
        explained.or_else(|| self.choices.iter().find(|choice| choice.is_right)?.explanation.clone())
    }
}
