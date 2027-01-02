use std::sync::Arc;

use ferristube_backend::downloads::percent;
use ferristube_downloads::{Item, Snapshot, State};
use ferristube_gpui_sys::Progress;
use ferristube_phone_sys::{DownloadNotice, forget_downloaded, show_downloads, tell_downloaded};
use ferristube_text as text;
use ferristube_ui::downloads::{megabytes, title};
use gpui::Context;

use super::DownloadList;

// What happens while nobody sees the app.
#[derive(Default)]
pub struct Away {
    is_away: bool,
    // The title of the last one that ended, and how many did.
    finished: Option<(String, usize)>,
    failed: Option<(String, usize)>,
    has_told: bool,
    shown: Option<DownloadNotice>,
}

fn count(place: &mut Option<(String, usize)>, item: &Item) {
    let before = place.as_ref().map_or(0, |(_, count)| *count);
    *place = Some((title(item, false), before + 1));
}

impl Away {
    pub fn compare(&mut self, old: &Snapshot, new: &Snapshot) {
        if !self.is_away || !old.is_loaded {
            return;
        }
        let was_active = |item: &Arc<Item>| {
            old.items
                .iter()
                .any(|old| old.id == item.id && matches!(old.state, State::Waiting | State::Downloading { .. }))
        };
        for item in &new.items {
            match &item.state {
                State::Finished(_) if was_active(item) => count(&mut self.finished, item),
                State::Failed(_) | State::Paused(Some(_)) if was_active(item) => count(&mut self.failed, item),
                _ => {}
            }
        }
    }

    // Once nothing goes on any more.
    fn tell(&mut self) {
        let (told, has_failed) = match (self.failed.take(), self.finished.take()) {
            (Some(failed), _) => (failed, true),
            (None, Some(finished)) => (finished, false),
            (None, None) => return,
        };
        self.has_told = true;
        match told {
            (title, 1) if has_failed => tell_downloaded(&title, text::phone_downloads::FAILED_ONE.get()),
            (title, 1) => tell_downloaded(&title, text::download_state::DOWNLOADED.get()),
            (_, count) if has_failed => tell_downloaded(&text::phone_downloads::failed_videos(count), ""),
            (_, count) => tell_downloaded(&text::phone_downloads::done_videos(count), ""),
        }
    }
}

impl DownloadList {
    pub(super) fn is_away(&self) -> bool {
        self.away.is_away
    }

    // The person left the app, or came back.
    pub fn set_away(&mut self, is_away: bool, cx: &mut Context<Self>) {
        self.away.is_away = is_away;
        if is_away {
            return;
        }
        (self.away.finished, self.away.failed) = (None, None);
        if std::mem::take(&mut self.away.has_told) {
            forget_downloaded();
        }
        self.is_stopped = false;
        self.follow_hold(cx);
        self.retry_lost(cx);
    }

    // The phone keeps the app running for as long as it shows this.
    pub(super) fn tell_phone(&mut self, _: &mut Context<Self>) {
        let now = self.notice();
        if now.is_none() && self.away.is_away && !self.is_stopped {
            self.away.tell();
        }
        // The other words change all the time, and Android only takes a few of these each second.
        let key = |notice: &DownloadNotice| (notice.title.clone(), notice.percent, notice.is_busy);
        if now.as_ref().map(key) != self.away.shown.as_ref().map(key) {
            show_downloads(now.as_ref());
            self.away.shown = now;
        }
    }

    fn notice(&self) -> Option<DownloadNotice> {
        if self.is_stopped || (self.round.active == 0 && self.exports.is_empty()) {
            return None;
        }
        let items = &self.known.snapshot().items;
        let is_active = |item: &&Arc<Item>| matches!(item.state, State::Waiting | State::Downloading { .. });
        let only = items.iter().find(is_active).filter(|_| self.round.active == 1);
        if self.round.active == 0 {
            let text = text::phone_downloads::videos(self.exports.len());
            return Some(DownloadNotice {
                title: text::phone_downloads::SAVING.get().into(),
                text,
                percent: None,
                is_busy: true,
            });
        }
        if let Some(reason) = self.waits_for() {
            let text = match only {
                Some(item) => title(item, false),
                None => text::phone_downloads::videos(self.round.active),
            };
            return Some(DownloadNotice { title: reason.get().into(), text, percent: None, is_busy: false });
        }
        let percent = match (only, self.round.progress) {
            (Some(item), _) => item.size.map(|_| percent(item) as u8),
            (None, Progress::Running(percent)) => Some(percent),
            _ => None,
        };
        Some(match only {
            Some(item) => {
                let text = match (percent, item.size) {
                    (Some(percent), Some(size)) => {
                        text::download_state::progress(text::download_state::ProgressValues {
                            percent: &percent.to_string(),
                            size: &megabytes(size),
                        })
                    }
                    _ => text::download_state::GETTING_READY.get().into(),
                };
                DownloadNotice { title: title(item, false), text, percent, is_busy: true }
            }
            None => {
                let title = text::downloads::running(self.round.active);
                let text = percent.map(|percent| format!("{percent}%")).unwrap_or_default();
                DownloadNotice { title, text, percent, is_busy: true }
            }
        })
    }
}
