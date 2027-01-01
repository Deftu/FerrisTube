use std::ops::RangeInclusive;

use crate::output::Frame;

const ROUGH_STEP: usize = 4;

// The next bit of a sound that another one takes over from, without a click.
pub struct Tail {
    frames: Box<[Frame]>,
    next: usize,
    end: usize,
}

impl Tail {
    pub fn new(length: usize) -> Self {
        Self { frames: vec![(0.0, 0.0); length].into(), next: 0, end: 0 }
    }

    // Keeps the start of the old sound, which has `old` frames. Returns where in `sound` the new one goes on: where its
    // waves fit best, close to `new`. Otherwise both could cancel each other out for a moment.
    pub fn join(&mut self, sound: (&[Frame], &[Frame]), old: usize, new: usize) -> usize {
        let (first, second) = sound;
        let at = |index: usize| match first.get(index) {
            Some(frame) => *frame,
            None => second[index - first.len()],
        };
        let length = old.min(self.frames.len());
        (self.next, self.end) = (0, length);
        for (index, kept) in self.frames[..length].iter_mut().enumerate() {
            *kept = at(index);
        }
        let reach = self.frames.len() / 2;
        let least = new.saturating_sub(reach).max(old);
        let most = (new + reach).min((first.len() + second.len()).saturating_sub(length));
        if length == 0 || least >= most {
            return new;
        }
        let difference = |start: usize, step: usize| -> f32 {
            let old = self.frames[..length].iter().enumerate().step_by(step);
            old.map(|(index, old)| (old.0 + old.1 - at(start + index).0 - at(start + index).1).abs()).sum()
        };
        let best = |starts: RangeInclusive<usize>, step: usize| {
            starts.step_by(step).min_by(|&a, &b| difference(a, step).total_cmp(&difference(b, step))).unwrap_or(new)
        };
        let rough = best(least..=most, ROUGH_STEP);
        best(rough.saturating_sub(ROUGH_STEP).max(least)..=(rough + ROUGH_STEP).min(most), 1)
    }

    pub fn clear(&mut self) {
        (self.next, self.end) = (0, 0);
    }

    pub fn is_over(&self) -> bool {
        self.next == self.end
    }

    pub fn mix(&mut self, (left, right): Frame) -> Frame {
        if self.is_over() {
            return (left, right);
        }
        let old = self.frames[self.next];
        self.next += 1;
        let share = self.next as f32 / (self.end + 1) as f32;
        (old.0 + (left - old.0) * share, old.1 + (right - old.1) * share)
    }
}
