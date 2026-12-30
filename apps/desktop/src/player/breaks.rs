use std::mem::{replace, take};
use std::time::Duration;

use anyhow::Context as _;
use ferristube_backend::AdBreak;
use ferristube_innertube::{Ad, BreakPlace, BreakRequest, PlannedBreak, PlayState, Player};
use gpui::{Context, Task};
use tokio::time::timeout;

use super::view::{PlayerView, Stage};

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

struct Entry {
    place: BreakPlace,
    is_marked: bool,
    ads: Vec<Ad>,
    // Taken when it's sent.
    request: Option<BreakRequest>,
    load: Option<Task<()>>,
    is_due: bool,
    is_over: bool,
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
        let Some(request) = self.request.as_ref().filter(|_| !self.is_over) else { return false };
        let (start, end) = match self.place {
            BreakPlace::During { start, end } => (start, end),
            BreakPlace::AfterVideo => (duration, duration),
        };
        self.is_due || (start - request.early..=end).contains(&position)
    }

    fn is_answered(&self) -> bool {
        self.request.is_none() && self.load.is_none()
    }
}

impl Breaks {
    pub fn new(player: &Player, start: f64) -> Self {
        let entries = player.breaks.iter().map(Into::into).collect();
        Self { entries, position: start, running: None }
    }

    // The starts of the ones that the progress bar shows.
    pub fn marks(&self) -> impl Iterator<Item = f64> {
        self.entries.iter().filter(|entry| entry.is_marked && !entry.is_over).filter_map(|entry| match entry.place {
            BreakPlace::During { start, .. } => Some(start),
            BreakPlace::AfterVideo => None,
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

    fn advance(&mut self, position: f64) {
        let last = replace(&mut self.position, position);
        for entry in &mut self.entries {
            entry.is_due |= entry.contains(position)
                || matches!(entry.place, BreakPlace::During { start, .. } if last < start && start <= position);
        }
    }
}

impl PlayerView {
    // Runs for every frame.
    pub(super) fn pass_breaks(&mut self, cx: &mut Context<Self>) {
        if self.breaks.entries.is_empty() || !matches!(self.stage, Stage::Video) || self.progress.is_dragged() {
            return;
        }
        let Some(content) = &self.content else { return };
        let status = content.screen.playback.status();
        if status.error.is_some() {
            return;
        }
        let (position, duration) = (status.position, content.player.duration);
        self.breaks.advance(position);
        let entries = &self.breaks.entries;
        let near = entries.iter().position(|entry| entry.is_near(position, duration));
        let ready =
            entries.iter().position(|entry| entry.is_during() && entry.is_due && !entry.is_over && entry.is_answered());
        if (near.is_none() && ready.is_none()) || !self.is_playing() {
            return;
        }
        if let Some(index) = near {
            self.ask_for_break(index, position, cx);
        }
        if let Some(index) = ready {
            self.start_break(index, position, cx);
        }
    }

    // Returns true while the end of the video has to wait for its ads.
    pub(super) fn pass_last_break(&mut self, position: f64, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.breaks.entries.iter().position(|entry| !entry.is_during() && !entry.is_over) else {
            return false;
        };
        if !replace(&mut self.breaks.entries[index].is_due, true) {
            cx.notify();
        }
        self.ask_for_break(index, position, cx);
        !self.breaks.entries[index].is_answered() || self.start_break(index, position, cx)
    }

    fn ask_for_break(&mut self, index: usize, position: f64, cx: &mut Context<Self>) {
        let (Some(content), Some(entry)) = (&self.content, self.breaks.entries.get_mut(index)) else { return };
        let Some(request) = entry.request.take() else { return };
        let (youtube, player, place) = (self.backend.youtube.clone(), content.player.clone(), entry.place);
        let nonce = content.reports.nonce().to_owned();
        let load = self.backend.run(async move {
            let answer = youtube.ad_break(&player, &request, place, position, &nonce);
            timeout(PATIENCE, answer).await.context("YouTube took too long to answer")?
        });
        entry.load = Some(cx.spawn(async move |this, cx| {
            let ads = load.await;
            let _ = this.update(cx, |this, cx| {
                let Some(entry) = this.breaks.entries.get_mut(index) else { return };
                entry.load = None;
                match ads {
                    Ok(ads) => entry.ads.extend(ads),
                    Err(error) => log::warn!("the ads for a break didn't load: {error:#}"),
                }
                entry.is_over = entry.ads.is_empty();
                this.wake(cx);
            });
        }));
    }

    // Returns false if there is nothing to show.
    fn start_break(&mut self, index: usize, position: f64, cx: &mut Context<Self>) -> bool {
        let Some(entry) = self.breaks.entries.get_mut(index) else { return false };
        let (place, ads) = (entry.place, take(&mut entry.ads));
        entry.is_over = true;
        cx.notify();
        if ads.is_empty() {
            return false;
        }
        self.end_hold(cx);
        self.menu = None;
        self.close_context_menu(cx);
        self.progress.reset();
        let rate = self.rate();
        let Some(content) = &mut self.content else { return false };
        // The time that the ads take doesn't count as watching the video.
        for url in content.reports.update(position, rate, PlayState::Paused) {
            let youtube = self.backend.youtube.clone();
            self.backend.forget(async move { youtube.report(url).await });
        }
        content.screen.playback.pause();
        self.is_held_back = false;
        self.breaks.running = Some(place);
        self.ads = AdBreak::new(ads);
        self.next_ad(cx);
        true
    }
}
