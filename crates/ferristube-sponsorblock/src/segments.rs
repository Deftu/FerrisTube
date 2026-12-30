use ferristube_extension::{Options, Segment, SegmentAction};

use crate::categories::action;
use crate::submission::Submission;

// YouTube rounds a video's length, and the player and the submitter can each be off by a second.
const LENGTH_TOLERANCE: f64 = 2.0;

struct Merged {
    segment: Segment,
    longest: f64,
}

// `submissions` are sorted by their start.
pub fn segments(submissions: &[Submission], video_length: Option<f64>, options: &Options) -> Vec<Segment> {
    let mut merged: Vec<Merged> = Vec::with_capacity(submissions.len());
    for submission in submissions {
        let Some(action) = action(options, submission.category) else { continue };
        let Some(end) = end(submission, video_length) else { continue };
        let start = submission.range.start;
        let length = end - start;

        let overlapping = merged.iter_mut().find(|other| {
            action != SegmentAction::Show && other.segment.action == action && start <= other.segment.range.end
        });
        if let Some(other) = overlapping {
            other.segment.range.end = other.segment.range.end.max(end);
            if length > other.longest {
                other.longest = length;
                other.segment.id = submission.id.clone();
                other.segment.name = submission.category.short_name;
                other.segment.colour = submission.category.colour;
            }
            continue;
        }

        let segment = Segment {
            id: submission.id.clone(),
            range: start..end,
            name: submission.category.short_name,
            colour: submission.category.colour,
            action,
        };
        merged.push(Merged { segment, longest: length });
    }

    let segments: Vec<_> = merged.into_iter().map(|merged| merged.segment).collect();
    segments.iter().filter(|segment| !is_skipped_anyway(segment, &segments)).cloned().collect()
}

fn end(submission: &Submission, video_length: Option<f64>) -> Option<f64> {
    let range = &submission.range;
    let is_outdated =
        video_length.zip(submission.video_length).is_some_and(|(now, then)| (now - then).abs() > LENGTH_TOLERANCE);
    let length = video_length.or(submission.video_length).unwrap_or(f64::INFINITY);
    let fits = range.start < length && range.end <= length + LENGTH_TOLERANCE;
    (!is_outdated && fits).then_some(range.end.min(length))
}

fn is_skipped_anyway(segment: &Segment, all: &[Segment]) -> bool {
    segment.action == SegmentAction::Ask
        && all.iter().any(|other| {
            other.action == SegmentAction::Skip
                && other.range.start <= segment.range.start
                && other.range.end >= segment.range.end
        })
}
