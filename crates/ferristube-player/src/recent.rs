use std::collections::VecDeque;
use std::collections::vec_deque::Iter;
use std::mem::replace;

use ffmpeg_next::Rational;
use ffmpeg_next::frame::Audio as AudioFrame;

// Decoded sound that hasn't been played yet, so that another speed can begin without decoding it again.
pub struct Recent {
    frames: VecDeque<AudioFrame>,
    time_base: f64,
}

impl Recent {
    pub fn new(time_base: Rational) -> Self {
        Self { frames: VecDeque::new(), time_base: f64::from(time_base) }
    }

    // Takes the frame, and leaves an old one for the decoder to fill. What ends before `position` isn't needed any more.
    pub fn keep(&mut self, frame: &mut AudioFrame, position: f64) {
        let mut spare = None;
        while self.frames.get(1).is_some_and(|next| self.start_of(next).is_none_or(|start| start <= position)) {
            spare = self.frames.pop_front();
        }
        self.frames.push_back(replace(frame, spare.unwrap_or_else(AudioFrame::empty)));
    }

    pub fn start(&self) -> Option<f64> {
        self.start_of(self.frames.front()?)
    }

    pub fn first(&self) -> Option<&AudioFrame> {
        self.frames.front()
    }

    pub fn iter(&self) -> Iter<'_, AudioFrame> {
        self.frames.iter()
    }

    pub fn clear(&mut self) {
        self.frames.clear();
    }

    fn start_of(&self, frame: &AudioFrame) -> Option<f64> {
        Some(frame.pts()? as f64 * self.time_base)
    }
}
