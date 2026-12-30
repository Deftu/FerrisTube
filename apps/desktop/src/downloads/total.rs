use ferristube_backend::downloads::Round;
use ferristube_gpui_sys::Progress;
use gpui::{App, Context, Entity, EventEmitter};

use super::{DownloadList, Shared};

// Everything there was to do is done, and nothing failed.
pub struct RoundDone;

// How far all the downloads together are. Only tells about what somebody can see, not about every byte.
pub struct Total(Round);

impl EventEmitter<RoundDone> for Total {}

impl Total {
    pub(super) fn new(list: &Entity<DownloadList>, cx: &mut Context<Self>) -> Self {
        cx.observe(list, |this, list, cx| {
            let snapshot = list.read(cx).snapshot().clone();
            let before = this.shown();
            if this.0.follow(&snapshot) {
                cx.emit(RoundDone);
            }
            if before != this.shown() {
                cx.notify();
            }
        })
        .detach();
        Self(Round::default())
    }

    fn shown(&self) -> (Progress, usize, usize) {
        (self.progress(), self.active(), self.unseen())
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().total.clone()
    }

    pub fn progress(&self) -> Progress {
        self.0.progress
    }

    pub fn active(&self) -> usize {
        self.0.active
    }

    pub fn unseen(&self) -> usize {
        self.0.unseen.len()
    }

    pub fn see(&mut self, cx: &mut Context<Self>) {
        if !self.0.unseen.is_empty() {
            self.0.unseen.clear();
            cx.notify();
        }
    }
}
