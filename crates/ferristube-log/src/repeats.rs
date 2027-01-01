use std::time::{Duration, Instant};

use log::Level;

const SPAN: Duration = Duration::from_secs(10);
const MOST: usize = 16;
// Enough to recognize it.
const SHOWN: usize = 160;

// Something that goes wrong for each frame would fill the files with the same line, so those are counted instead.
#[derive(Default)]
pub struct Repeats {
    known: Vec<Known>,
}

struct Known {
    level: Level,
    part: String,
    text: String,
    since: Instant,
    count: u32,
}

pub struct Repeated {
    pub level: Level,
    pub part: String,
    pub text: String,
}

impl Repeats {
    // Whether it was written just now, and so doesn't have to be written again.
    pub fn is_known(&mut self, level: Level, part: &str, text: &str) -> bool {
        let same = self.known.iter_mut().find(|known| known.text == text && known.level == level && known.part == part);
        match same {
            Some(known) => {
                known.count += 1;
                true
            }
            None => false,
        }
    }

    // What was last written. Gives back the one that had to make room.
    pub fn remember(&mut self, level: Level, part: &str, text: &str) -> Option<Repeated> {
        let oldest = (self.known.len() == MOST).then(|| self.known.remove(0));
        self.known.push(Known { level, part: part.into(), text: text.into(), since: Instant::now(), count: 0 });
        oldest.and_then(Known::told)
    }

    // Those whose time is over, or all of them.
    pub fn take(&mut self, all: bool) -> Vec<Repeated> {
        let over = self.known.iter().take_while(|known| all || known.since.elapsed() >= SPAN).count();
        self.known.drain(..over).filter_map(Known::told).collect()
    }

    // When to look again. Nothing as long as nothing is repeated.
    pub fn due(&self) -> Option<Duration> {
        let waits = self.known.iter().find(|known| known.count > 0)?;
        Some(SPAN.saturating_sub(waits.since.elapsed()))
    }
}

impl Known {
    fn told(self) -> Option<Repeated> {
        let shown = &self.text[..self.text.floor_char_boundary(SHOWN)];
        let shown = shown.lines().next().unwrap_or_default();
        let text = match self.count {
            0 => return None,
            1 => format!("once more: {shown}"),
            count => format!("the same {count} more times: {shown}"),
        };
        Some(Repeated { level: self.level, part: self.part, text })
    }
}
