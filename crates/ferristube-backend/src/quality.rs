use ferristube_innertube::{Player, VideoFormat};
use ferristube_player::Playback;
use gpui::Task;

use crate::hdr::Hdr;
use crate::screen::sphere;

// How many rows a picture should have.
#[derive(Clone, Copy)]
pub enum Rows {
    Chosen(u32),
    // As many as the player has.
    Shown(u32),
}

impl Rows {
    // Of a picture that goes all around the person, only a part shows. The website takes twice as much then, too.
    pub fn of(self, player: &Player) -> u32 {
        match self {
            Self::Chosen(rows) => rows,
            Self::Shown(rows) if player.videos.first().is_some_and(|format| sphere(format).is_some()) => {
                player.easy_rows(2 * rows)
            }
            Self::Shown(rows) => player.easy_rows(rows),
        }
    }
}

pub struct Quality {
    pub format: VideoFormat,
    // What the menu says. Nothing means Auto.
    pub choice: Option<String>,
}

pub struct Qualities {
    // The best first.
    pub offered: Vec<VideoFormat>,
    pub shown: Quality,
    // Loads in the playback while the shown one keeps playing.
    pub opened: Option<Quality>,
    pub requested: Option<(Quality, Task<()>)>,
    // Auto doesn't try these again.
    pub failed: Vec<String>,
}

// Whether the quality that was opened last shows now.
pub enum Settled {
    // It still loads, or there is none.
    No { has_new_picture: bool },
    Yes,
    Failed(Quality),
}

impl Qualities {
    pub fn new(format: VideoFormat, offered: Vec<VideoFormat>) -> Self {
        Self { offered, shown: Quality { format, choice: None }, opened: None, requested: None, failed: Vec::new() }
    }

    pub fn wanted(&self) -> &Quality {
        self.requested.as_ref().map(|(quality, _)| quality).or(self.opened.as_ref()).unwrap_or(&self.shown)
    }

    pub fn wanted_mut(&mut self) -> &mut Quality {
        self.requested.as_mut().map(|(quality, _)| quality).or(self.opened.as_mut()).unwrap_or(&mut self.shown)
    }

    // Without a label, it's what Auto takes.
    pub fn format_of(&self, label: Option<&str>, player: &Player, hdr: Hdr, rows: u32) -> Option<VideoFormat> {
        match label {
            Some(label) => self.offered.iter().find(|format| format.label == *label),
            None => hdr.best(player, Rows::Shown(rows).of(player)),
        }
        .cloned()
    }

    // Returns what has to be loaded for it, if that is another one.
    pub fn choose(&mut self, format: VideoFormat, choice: Option<String>) -> Option<Quality> {
        self.failed.clear();
        if self.opened.is_none() && format.label == self.shown.format.label {
            self.requested = None;
            self.shown.choice = choice;
        } else if format.label == self.wanted().format.label {
            self.wanted_mut().choice = choice;
        } else {
            return Some(Quality { format, choice });
        }
        None
    }

    pub fn settle(&mut self, playback: &Playback) -> Settled {
        let Some(quality) = self.opened.take() else { return Settled::No { has_new_picture: false } };
        // The playback notes a failure when it's polled. In this order, one in between isn't taken for a success.
        let is_pending = playback.is_picture_pending();
        let has_new_picture = playback.poll();
        if playback.take_failed_video() {
            Settled::Failed(quality)
        } else if is_pending {
            self.opened = Some(quality);
            Settled::No { has_new_picture }
        } else {
            self.shown = quality;
            Settled::Yes
        }
    }

    pub fn upgrade(&self, player: &Player, hdr: Hdr, rows: u32) -> Option<VideoFormat> {
        if self.requested.is_some() || self.opened.is_some() || self.shown.choice.is_some() {
            return None;
        }
        let best = hdr.best(player, Rows::Shown(rows).of(player))?;
        let rank = |format: &VideoFormat| (format.quality, format.is_hdr);
        let is_better = rank(best) > rank(&self.shown.format) && !self.failed.contains(&best.label);
        is_better.then(|| best.clone())
    }
}
