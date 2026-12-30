use std::time::{Duration, Instant};

use ferristube_extension::{Segment, SegmentAction};
use gpui::SharedString;

const NOTICE_TIME: Duration = Duration::from_secs(3);

// The parts of a video that an extension knows about, and what the person did with them.
#[derive(Default)]
pub struct Segments {
    marks: Vec<Mark>,
    // Ids of the ones that the user went back to.
    kept: Vec<String>,
    skipped: Option<(usize, Instant)>,
}

pub struct Mark {
    pub segment: Segment,
    pub skip_label: SharedString,
    pub skipped_label: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prompt {
    Skip(usize),
    Undo(usize),
}

impl From<Segment> for Mark {
    fn from(segment: Segment) -> Self {
        let name = segment.name;
        Self { segment, skip_label: format!("Skip {name}").into(), skipped_label: format!("{name} skipped").into() }
    }
}

impl Segments {
    pub fn set(&mut self, segments: Vec<Segment>) {
        self.marks = segments.into_iter().map(Into::into).collect();
        self.skipped = None;
    }

    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    fn at(&self, position: f64, action: SegmentAction) -> Option<usize> {
        self.marks.iter().position(|Mark { segment, .. }| {
            segment.action == action && segment.range.contains(&position) && !self.kept.contains(&segment.id)
        })
    }

    pub fn name_at(&self, position: f64) -> Option<&'static str> {
        self.marks.iter().find(|mark| mark.segment.range.contains(&position)).map(|mark| mark.segment.name)
    }

    // The one that is skipped without a question.
    pub fn due(&self, position: f64) -> Option<usize> {
        self.at(position, SegmentAction::Skip)
    }

    pub fn prompt(&self, position: f64) -> Option<Prompt> {
        match self.skipped {
            Some((index, at)) if at.elapsed() < NOTICE_TIME => Some(Prompt::Undo(index)),
            _ => self.at(position, SegmentAction::Ask).map(Prompt::Skip),
        }
    }

    // Returns where the video goes on.
    pub fn skip(&mut self, index: usize) -> Option<f64> {
        let end = self.marks.get(index)?.segment.range.end;
        self.skipped = Some((index, Instant::now()));
        Some(end)
    }

    // Returns where it began. It isn't skipped again.
    pub fn undo(&mut self, index: usize) -> Option<f64> {
        self.skipped = None;
        let segment = &self.marks.get(index)?.segment;
        self.kept.push(segment.id.clone());
        Some(segment.range.start)
    }
}
