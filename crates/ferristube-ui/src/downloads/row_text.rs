use std::sync::Arc;

use ferristube_backend::downloads::percent;
use ferristube_downloads::{Item, ProblemKind, State};
use gpui::SharedString;
use jiff::Timestamp;

use super::text::{megabytes, saved_facts, title};

// In the order the panel shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Running,
    Paused,
    Waiting,
    Failed,
    // YouTube warns of the video, and the person has to agree first.
    Warned,
    Finished,
}

impl Kind {
    pub fn of(item: &Item) -> Self {
        match &item.state {
            State::Downloading { .. } => Self::Running,
            State::Paused(_) => Self::Paused,
            State::Waiting => Self::Waiting,
            State::Failed(problem) if problem.kind == ProblemKind::Warning => Self::Warned,
            State::Failed(_) => Self::Failed,
            State::Finished(_) => Self::Finished,
        }
    }
}

// What a row says. Made again only when its download changes.
pub struct RowText {
    pub item: Arc<Item>,
    // Among those that wait, from 0.
    pub place: usize,
    pub kind: Kind,
    pub key: SharedString,
    pub title: SharedString,
    pub facts: SharedString,
}

impl RowText {
    pub fn new(item: Arc<Item>, place: usize, is_better: bool) -> Self {
        Self {
            kind: Kind::of(&item),
            key: item.id.to_string().into(),
            title: title(&item, is_better).into(),
            facts: facts(&item, place).into(),
            place,
            item,
        }
    }

    // Those need more than one line.
    pub fn is_problem(&self) -> bool {
        matches!(self.item.state, State::Failed(_) | State::Paused(Some(_)))
    }
}

pub fn finished_at(item: &Item) -> Option<Timestamp> {
    if let State::Finished(at) = item.state { Some(at) } else { None }
}

fn facts(item: &Item, place: usize) -> String {
    let share = item.size.map(|size| format!("{}% of {}", percent(item), megabytes(size)));
    match &item.state {
        State::Waiting if place == 0 => "Next in line".into(),
        State::Waiting => format!("{} in line", ordinal(place + 1)),
        State::Downloading { speed } => match (share, time_left(item, *speed)) {
            (None, _) => "Getting ready...".into(),
            (Some(share), None) => share,
            (Some(share), Some(left)) => format!("{share}, {left} left"),
        },
        State::Paused(None) => share.map_or_else(|| "Paused".into(), |share| format!("Paused at {share}")),
        State::Paused(Some(problem)) | State::Failed(problem) => problem.message.clone(),
        State::Finished(at) => saved_facts(item, *at),
    }
}

fn time_left(item: &Item, speed: u64) -> Option<String> {
    let seconds = item.size?.saturating_sub(item.saved).checked_div(speed)?;
    let minutes = seconds.div_ceil(60);
    Some(match (minutes / 60, minutes % 60) {
        _ if seconds < 60 => "less than 1 min".into(),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    })
}

fn ordinal(number: usize) -> String {
    let ending = match (number % 100, number % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{number}{ending}")
}
