use std::collections::{HashMap, VecDeque};

use ferristube_gpui_sys::write_date;
use gpui::{App, Global, SharedString};
use jiff::civil::Date;

use crate::settings::Settings;

const MAX_KNOWN: usize = 500;

// When the videos came out whose pages were open, for their cards.
#[derive(Default)]
pub struct ExactDates {
    known: HashMap<SharedString, SharedString>,
    // The oldest first.
    order: VecDeque<SharedString>,
}

impl Global for ExactDates {}

impl ExactDates {
    // `date` is a day as YouTube writes it.
    pub fn learn(video_id: &SharedString, date: &str, cx: &mut App) {
        let Some(date) = shown_day(date, true) else { return };
        let dates = cx.default_global::<Self>();
        if dates.known.insert(video_id.clone(), date).is_none() {
            dates.order.push_back(video_id.clone());
        }
        if dates.order.len() > MAX_KNOWN
            && let Some(oldest) = dates.order.pop_front()
        {
            dates.known.remove(&oldest);
        }
    }

    // Only if the person wants to see it.
    pub fn of(video_id: &str, cx: &App) -> Option<SharedString> {
        let is_on = cx.global::<Settings>().exact_dates;
        is_on.then(|| cx.try_global::<Self>()?.known.get(video_id).cloned()).flatten()
    }
}

// The day as the person would write it. In another language than English, YouTube already does.
pub fn shown_day(text: &str, is_day: bool) -> Option<SharedString> {
    // Arabic has marks between the numbers that mix them up where no Arabic word stands beside them.
    let plain = || text.replace(['\u{200e}', '\u{200f}'], "").into();
    local_date(text).or_else(|| is_day.then(plain))
}

// With the same words, but as the person's system writes dates.
fn local_date(text: &str) -> Option<SharedString> {
    let (words, date) = read_date(text)?;
    let date = write_date(date.year().try_into().ok()?, date.month().try_into().ok()?, date.day().try_into().ok()?)?;
    Some(format!("{words}{date}").into())
}

// With the words before it: YouTube writes "Mar 5, 2007", or "Premiered Mar 5, 2007". Nothing for anything else.
fn read_date(text: &str) -> Option<(&str, Date)> {
    let start = text.rmatch_indices(' ').nth(2).map_or(0, |(space, _)| space + 1);
    let (words, date) = text.split_at_checked(start)?;
    Some((words, Date::strptime("%b %d, %Y", date).ok()?))
}
