use std::ops::Range;

// A shorter section would spend its time seeking.
pub const SHORTEST_SECTION: f64 = 1.0;
// The chapter ends this much sooner, so that none of the next one plays.
const EARLY: f64 = 1.0;
const SHORTEST_CHAPTER: f64 = 0.5;
// How far beside the chapter the video can go before it no longer repeats.
const SLACK: f64 = 1.0;

// The part of the video that repeats.
#[derive(Default)]
pub struct SectionLoop {
    pub range: Option<Range<f64>>,
    // To repeat as soon as the video is there.
    pub wanted: Option<Range<f64>>,
    pub drag: Option<Edge>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

// A chapter that repeats.
#[derive(Clone, Debug, PartialEq)]
pub struct ChapterLoop(pub Range<f64>);

impl SectionLoop {
    pub fn is_dragged(&self) -> bool {
        self.drag.is_some()
    }

    // What repeats or is about to, for when the same video loads again.
    pub fn take_range(&mut self) -> Option<Range<f64>> {
        self.wanted.take().or_else(|| self.range.take())
    }

    // Until the other end is marked too, it's the video's own.
    pub fn mark(&mut self, edge: Edge, position: f64, duration: f64) {
        let range = self.range.take().unwrap_or(0.0..duration);
        self.range = Some(match edge {
            Edge::Start => {
                let start = position.clamp(0.0, (duration - SHORTEST_SECTION).max(0.0));
                start..if range.end >= start + SHORTEST_SECTION { range.end } else { duration }
            }
            Edge::End => {
                let end = position.clamp(SHORTEST_SECTION.min(duration), duration);
                (if range.start <= end - SHORTEST_SECTION { range.start } else { 0.0 })..end
            }
        });
    }

    // The other handle stays where it is.
    pub fn pull(&mut self, position: f64, duration: f64) {
        let (Some(edge), Some(range)) = (self.drag, &mut self.range) else { return };
        match edge {
            Edge::Start => range.start = position.clamp(0.0, (range.end - SHORTEST_SECTION).max(0.0)),
            Edge::End => range.end = position.clamp((range.start + SHORTEST_SECTION).min(duration), duration),
        }
    }

    // Where to go on from, once it's over.
    pub fn start_after(&self, position: f64) -> Option<f64> {
        self.range.as_ref().filter(|range| position >= range.end).map(|range| range.start)
    }
}

impl ChapterLoop {
    // Where the last moment is that plays.
    pub fn last(&self) -> f64 {
        (self.0.end - EARLY).max(self.0.start + SHORTEST_CHAPTER)
    }

    // Where to go on from, once it's over.
    pub fn start_after(&self, position: f64) -> Option<f64> {
        (position >= self.last()).then_some(self.0.start)
    }

    pub fn is_left_at(&self, position: f64) -> bool {
        !(self.0.start - SLACK..=self.last()).contains(&position)
    }
}
