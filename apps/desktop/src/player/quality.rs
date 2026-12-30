use ferristube_innertube::{Player, VideoFormat};
use gpui::Task;

use super::hdr::Hdr;
use super::screen::sphere;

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
            Self::Shown(rows) if player.videos.first().is_some_and(|format| sphere(format).is_some()) => 2 * rows,
            Self::Shown(rows) => rows,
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
