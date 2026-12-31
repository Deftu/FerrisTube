use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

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
    pub fn learn(video_id: &SharedString, date: &str, cx: &mut App) {
        let Some(date) = local_date(date) else { return };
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

// Written like 2007-03-05.
pub fn plain_date(text: &str) -> Option<Arc<str>> {
    Some(read_date(text)?.1.to_string().into())
}

// With the same words, but as the person's system writes dates.
pub fn local_date(text: &str) -> Option<SharedString> {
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
