use std::collections::HashSet;

use ferristube_downloads::{Item, Snapshot, State, VideoId};
use ferristube_gpui_sys::Progress;
use gpui::{App, Context, Entity, EventEmitter};

use super::{DownloadList, Shared, fraction};

// Everything there was to do is done, and nothing failed.
pub struct RoundDone;

// How far all the downloads together are. Only tells about what somebody can see, not about every byte.
pub struct Total {
    // Every download since there last was nothing to do, so that the number doesn't start over with each video.
    round: HashSet<VideoId>,
    progress: Progress,
    // How many wait or download.
    active: usize,
    // The ones that a problem has stopped.
    stuck: HashSet<VideoId>,
    // Those of them that the person hasn't seen yet.
    unseen: HashSet<VideoId>,
    is_loaded: bool,
}

impl EventEmitter<RoundDone> for Total {}

impl Total {
    pub(super) fn new(list: &Entity<DownloadList>, cx: &mut Context<Self>) -> Self {
        cx.observe(list, |this, list, cx| {
            let snapshot = list.read(cx).snapshot().clone();
            this.follow(&snapshot, cx);
        })
        .detach();
        Self {
            round: HashSet::new(),
            progress: Progress::None,
            active: 0,
            stuck: HashSet::new(),
            unseen: HashSet::new(),
            is_loaded: false,
        }
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().total.clone()
    }

    pub fn progress(&self) -> Progress {
        self.progress
    }

    pub fn active(&self) -> usize {
        self.active
    }

    pub fn unseen(&self) -> usize {
        self.unseen.len()
    }

    pub fn see(&mut self, cx: &mut Context<Self>) {
        if !self.unseen.is_empty() {
            self.unseen.clear();
            cx.notify();
        }
    }

    fn follow(&mut self, snapshot: &Snapshot, cx: &mut Context<Self>) {
        let before = (self.progress, self.active, self.unseen.len());
        if snapshot.is_loaded {
            self.find_stuck(snapshot);
            self.measure(snapshot, cx);
        } else {
            self.round.clear();
            self.progress = Progress::None;
            self.active = 0;
            self.stuck.clear();
            self.unseen.clear();
        }
        // What was wrong before the app started is no news.
        self.is_loaded = snapshot.is_loaded;
        if before != (self.progress, self.active, self.unseen.len()) {
            cx.notify();
        }
    }

    fn find_stuck(&mut self, snapshot: &Snapshot) {
        let is_stuck = |item: &Item| matches!(item.state, State::Failed(_) | State::Paused(Some(_)));
        if self.stuck.is_empty() && !snapshot.items.iter().any(|item| is_stuck(item)) {
            return;
        }
        let stuck: HashSet<_> = snapshot.items.iter().filter(|item| is_stuck(item)).map(|item| item.id).collect();
        self.unseen.retain(|id| stuck.contains(id));
        if self.is_loaded {
            self.unseen.extend(stuck.difference(&self.stuck));
        }
        self.stuck = stuck;
    }

    fn measure(&mut self, snapshot: &Snapshot, cx: &mut Context<Self>) {
        let is_active = |item: &Item| matches!(item.state, State::Waiting | State::Downloading { .. });
        self.active = snapshot.items.iter().filter(|item| is_active(item)).count();
        let was_over = matches!(self.progress, Progress::None | Progress::Failed(_));
        if was_over && self.active > 0 {
            self.round.clear();
        }
        let (mut done, mut count) = (0.0, 0_u32);
        let (mut is_measured, mut is_paused, mut has_failed, mut has_finished) = (false, false, false, false);
        for item in &snapshot.items {
            if is_active(item) {
                self.round.insert(item.id);
            } else if !self.round.contains(&item.id) {
                continue;
            }
            count += 1;
            match &item.state {
                State::Waiting => {}
                State::Downloading { .. } => is_measured |= item.size.is_some(),
                State::Paused(_) => is_paused = true,
                State::Failed(_) => has_failed = true,
                State::Finished(_) => has_finished = true,
            }
            done += if matches!(item.state, State::Finished(_)) { 1.0 } else { fraction(item).unwrap_or(0.0) };
        }
        // Never 100 before it's done.
        let percent = if count == 0 { 0 } else { ((done / count as f32 * 100.0) as u8).min(99) };
        self.progress = if self.active > 0 {
            // Before the first video's size is known, there is nothing to measure.
            if is_measured || percent > 0 { Progress::Running(percent) } else { Progress::Unknown }
        } else if is_paused {
            Progress::Paused(percent)
        } else if has_failed {
            Progress::Failed(percent)
        } else {
            self.round.clear();
            if has_finished && !was_over {
                cx.emit(RoundDone);
            }
            Progress::None
        };
    }
}
