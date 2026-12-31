use std::mem::{replace, take};
use std::time::Duration;

use anyhow::{Context, Result};
use ferristube_innertube::{Ad, BreakPlace, BreakRequest, PlannedBreak, Player, YouTube};
use gpui::Task;
use tokio::time::timeout;

// The video doesn't wait for ads that take longer, neither during it nor at its end.
const PATIENCE: Duration = Duration::from_secs(15);

// The ads during the video and after it.
#[derive(Default)]
pub struct Breaks {
    entries: Vec<Entry>,
    // Where the video was the last time, so that a short break isn't missed between two looks.
    position: f64,
    pub running: Option<BreakPlace>,
}

// What there is to do for them at one place in the video.
#[derive(Clone, Copy, Default)]
pub struct Due {
    // It's time to ask for the ads of this one.
    pub near: Option<usize>,
    // The ads of this one can start.
    pub ready: Option<usize>,
}

struct Entry {
    place: BreakPlace,
    is_marked: bool,
    ads: Vec<Ad>,
    // Taken when it's sent.
    request: Option<BreakRequest>,
    load: Option<Task<()>>,
    is_due: bool,
    is_over: bool,
    // Whether it may play. Until that's known, it isn't shown and nothing is loaded for it.
    is_settled: bool,
}

impl From<&PlannedBreak> for Entry {
    fn from(planned: &PlannedBreak) -> Self {
        Self {
            place: planned.place,
            is_marked: planned.is_marked,
            ads: planned.ads.clone(),
            request: planned.request.clone(),
            load: None,
            is_due: false,
            is_over: false,
            is_settled: true,
        }
    }
}

impl Entry {
    fn contains(&self, position: f64) -> bool {
        matches!(self.place, BreakPlace::During { start, end } if (start..=end).contains(&position))
    }

    fn is_during(&self) -> bool {
        matches!(self.place, BreakPlace::During { .. })
    }

    // Whether it's time to ask for the ads.
    fn is_near(&self, position: f64, duration: f64) -> bool {
        let Some(request) = self.request.as_ref().filter(|_| self.is_settled && !self.is_over) else { return false };
        let (start, end) = match self.place {
            BreakPlace::During { start, end } => (start, end),
            BreakPlace::AfterVideo => (duration, duration),
        };
        self.is_due || (start - request.early..=end).contains(&position)
    }

    fn is_answered(&self) -> bool {
        self.is_settled && self.request.is_none() && self.load.is_none()
    }
}

impl Breaks {
    pub fn new(player: &Player, start: f64) -> Self {
        let entries = player.breaks.iter().map(Into::into).collect();
        Self { entries, position: start, running: None }
    }

    // The starts of the ones that the progress bar shows.
    pub fn marks(&self) -> impl Iterator<Item = f64> {
        self.entries.iter().filter(|entry| entry.is_marked && entry.is_settled && !entry.is_over).filter_map(|entry| {
            match entry.place {
                BreakPlace::During { start, .. } => Some(start),
                BreakPlace::AfterVideo => None,
            }
        })
    }

    pub fn has_marks(&self) -> bool {
        self.marks().next().is_some()
    }

    pub fn on_seek(&mut self, position: f64) {
        self.position = position;
        for entry in &mut self.entries {
            let is_passed = matches!(entry.place, BreakPlace::During { start, .. } if start <= position);
            entry.is_due = entry.contains(position) || (entry.is_due && is_passed);
        }
    }

    // For a jump that nobody asked for, which mustn't leave out any ads.
    pub fn on_skip(&mut self, from: f64, to: f64) {
        for entry in &mut self.entries {
            entry.is_due |= matches!(entry.place, BreakPlace::During { start, .. } if start > from && start <= to);
        }
    }

    // Whether the video is over and only waits for the ads after it.
    pub fn is_holding_end(&self) -> bool {
        self.entries.iter().any(|entry| !entry.is_during() && entry.is_due && !entry.is_over)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    // Holds all of them back until each is settled.
    pub fn hold(&mut self) {
        self.entries.iter_mut().for_each(|entry| entry.is_settled = false);
    }

    // The next one to settle, with the ads that are known and whether there are more to ask YouTube for. What the video
    // is waiting for goes first.
    pub fn unsettled(&self) -> Option<(usize, &[Ad], bool)> {
        let open = self.entries.iter().enumerate().filter(|(_, entry)| !entry.is_settled);
        let (index, entry) = open.min_by_key(|(index, entry)| (!entry.is_due, *index))?;
        Some((index, &entry.ads, entry.request.is_some()))
    }

    // With the ads that are left of it. Without any, and with none to ask for, it's as if YouTube hadn't planned it.
    pub fn settle(&mut self, index: usize, ads: Vec<Ad>, has_more: bool) {
        let Some(entry) = self.entries.get_mut(index) else { return };
        entry.request.take_if(|_| !has_more);
        entry.is_over |= ads.is_empty() && !has_more;
        entry.ads = ads;
        entry.is_settled = true;
    }

    // Runs for every frame.
    pub fn pass(&mut self, position: f64, duration: f64) -> Due {
        self.advance(position);
        let find = |is_it: &dyn Fn(&Entry) -> bool| self.entries.iter().position(is_it);
        Due {
            near: find(&|entry| entry.is_near(position, duration)),
            ready: find(&|entry| entry.is_during() && entry.is_due && !entry.is_over && entry.is_answered()),
        }
    }

    // For the end of the video. Returns the break after it, and whether the video only now got there.
    pub fn pass_end(&mut self) -> Option<(usize, bool)> {
        let index = self.entries.iter().position(|entry| !entry.is_during() && !entry.is_over)?;
        Some((index, !replace(&mut self.entries[index].is_due, true)))
    }

    // What to ask YouTube, once.
    pub fn ask(&mut self, index: usize) -> Option<(BreakRequest, BreakPlace)> {
        let entry = self.entries.get_mut(index).filter(|entry| entry.is_settled)?;
        Some((entry.request.take()?, entry.place))
    }

    pub fn wait_for(&mut self, index: usize, load: Task<()>) {
        if let Some(entry) = self.entries.get_mut(index) {
            entry.load = Some(load);
        }
    }

    pub fn receive(&mut self, index: usize, ads: Result<Vec<Ad>>) {
        let Some(entry) = self.entries.get_mut(index) else { return };
        entry.load = None;
        match ads {
            Ok(ads) => entry.ads.extend(ads),
            Err(error) => log::warn!("the ads for a break didn't load: {error:#}"),
        }
        entry.is_over = entry.ads.is_empty();
    }

    pub fn is_answered(&self, index: usize) -> bool {
        self.entries.get(index).is_none_or(Entry::is_answered)
    }

    // Its ads, which only play once.
    pub fn take(&mut self, index: usize) -> Option<(BreakPlace, Vec<Ad>)> {
        let entry = self.entries.get_mut(index)?;
        entry.is_over = true;
        Some((entry.place, take(&mut entry.ads)))
    }

    fn advance(&mut self, position: f64) {
        let last = replace(&mut self.position, position);
        for entry in &mut self.entries {
            entry.is_due |= entry.contains(position)
                || matches!(entry.place, BreakPlace::During { start, .. } if last < start && start <= position);
        }
    }
}

pub async fn load_break(
    youtube: &YouTube,
    player: &Player,
    request: &BreakRequest,
    place: BreakPlace,
    position: f64,
    nonce: &str,
) -> Result<Vec<Ad>> {
    let answer = youtube.ad_break(player, request, place, position, nonce);
    timeout(PATIENCE, answer).await.context("YouTube took too long to answer")?
}
