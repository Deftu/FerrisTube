use std::time::Duration;

use super::RATE;

const STEP: usize = RATE / 50;
// Quieter than this is never speech, even in a silent room.
const QUIETEST: f32 = 0.0012;
// How much louder than the room speech is.
const ABOVE_ROOM: f32 = 2.5;
// The room is as loud as the quieter moments of the last while. Not the quietest one: many microphones start with
// nothing at all.
const MEMORY: usize = 150;
const QUIETER: usize = 5;
// Clicks are shorter.
const SHORTEST: usize = 4;
// Knocks and breaths are shorter than any word.
const SHORTEST_WORD: usize = 12;
// People stop for a moment between words.
const PAUSE: Duration = Duration::from_millis(1100);
// The first sound of a word can be too quiet to notice.
const LEAD: usize = 15 * STEP;
const LOUDEST: f32 = 0.2;

// Finds where speech starts and ends.
#[derive(Default)]
pub struct Speech {
    // How much of the sound was looked at.
    seen: usize,
    loudness: Vec<f32>,
    sorted: Vec<f32>,
    loud_steps: usize,
    all_loud_steps: usize,
    start: Option<usize>,
    last_loud: usize,
}

impl Speech {
    pub fn follow(&mut self, sound: &[f32]) {
        while let Some(step) = sound.get(self.seen..self.seen + STEP) {
            let loudness = (step.iter().map(|sample| sample * sample).sum::<f32>() / STEP as f32).sqrt();
            self.loudness.push(loudness);
            self.sorted.clear();
            self.sorted.extend_from_slice(&self.loudness[self.loudness.len().saturating_sub(MEMORY)..]);
            let quieter = self.sorted.len() / QUIETER;
            let (_, room, _) = self.sorted.select_nth_unstable_by(quieter, f32::total_cmp);
            self.seen += STEP;
            if loudness < (*room * ABOVE_ROOM).max(QUIETEST) {
                self.loud_steps = 0;
                if self.all_loud_steps < SHORTEST_WORD && self.seen - self.last_loud > samples(PAUSE) {
                    self.start = None;
                    self.all_loud_steps = 0;
                }
                continue;
            }
            self.loud_steps += 1;
            if self.loud_steps >= SHORTEST {
                self.last_loud = self.seen;
                self.all_loud_steps += 1;
                self.start.get_or_insert((self.seen - SHORTEST * STEP).saturating_sub(LEAD));
            }
        }
    }

    // From where on there is speech.
    pub fn start(&self) -> Option<usize> {
        self.start
    }

    pub fn is_over(&self) -> bool {
        self.start.is_some() && self.seen - self.last_loud > samples(PAUSE)
    }

    // Where the last word ends, with a little room.
    pub fn end(&self) -> usize {
        self.seen.min(self.last_loud + LEAD)
    }

    // How loud it is now, from 0 to 1 as an ear would say.
    pub fn level(&self) -> f32 {
        let loudness = self.loudness.last().copied().unwrap_or_default();
        ((loudness / QUIETEST).max(1.0).ln() / (LOUDEST / QUIETEST).ln()).min(1.0)
    }
}

pub fn samples(time: Duration) -> usize {
    (time.as_secs_f32() * RATE as f32) as usize
}
