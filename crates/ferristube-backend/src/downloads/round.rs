use std::collections::HashSet;

use ferristube_downloads::{Item, Snapshot, State, VideoId};
use ferristube_gpui_sys::Progress;

use super::fraction;

// How far all the downloads together are.
pub struct Round {
    // Every download since there last was nothing to do, so that the number doesn't start over with each video.
    known: HashSet<VideoId>,
    pub progress: Progress,
    // How many wait or download.
    pub active: usize,
    // The ones that a problem has stopped.
    stuck: HashSet<VideoId>,
    // Those of them that the person hasn't seen yet.
    pub unseen: HashSet<VideoId>,
    is_loaded: bool,
}

impl Default for Round {
    fn default() -> Self {
        Self {
            known: HashSet::new(),
            progress: Progress::None,
            active: 0,
            stuck: HashSet::new(),
            unseen: HashSet::new(),
            is_loaded: false,
        }
    }
}

impl Round {
    // Returns whether everything there was to do is done, and nothing failed.
    pub fn follow(&mut self, snapshot: &Snapshot) -> bool {
        let is_done = snapshot.is_loaded && {
            self.find_stuck(snapshot);
            self.measure(snapshot)
        };
        if !snapshot.is_loaded {
            *self = Self::default();
        }
        // What was wrong before the app started is no news.
        self.is_loaded = snapshot.is_loaded;
        is_done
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

    fn measure(&mut self, snapshot: &Snapshot) -> bool {
        let is_active = |item: &Item| matches!(item.state, State::Waiting | State::Downloading { .. });
        self.active = snapshot.items.iter().filter(|item| is_active(item)).count();
        let was_over = matches!(self.progress, Progress::None | Progress::Failed(_));
        if was_over && self.active > 0 {
            self.known.clear();
        }
        let (mut done, mut count) = (0.0, 0_u32);
        let (mut is_measured, mut is_paused, mut has_failed, mut has_finished) = (false, false, false, false);
        let mut is_done = false;
        for item in &snapshot.items {
            if is_active(item) {
                self.known.insert(item.id);
            } else if !self.known.contains(&item.id) {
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
            self.known.clear();
            is_done = has_finished && !was_over;
            Progress::None
        };
        is_done
    }
}
