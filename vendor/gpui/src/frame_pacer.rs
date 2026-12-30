use std::time::Duration;

use gpui_scheduler::Instant;

const TOLERANCE: Duration = Duration::from_millis(1);
/// Of the least interval, how much sooner a frame may come to be shown along with a picture.
const PICTURE_SLACK: u32 = 3;

/// Keeps limited frames on a steady cadence, whatever the display's rate is.
#[derive(Default)]
pub(crate) struct FramePacer {
    last_frame: Option<Instant>,
    pictures: Rate,
    /// How often the display asks while something wants to be drawn.
    refreshes: Rate,
}

/// The average time between two moments, as long as they follow each other steadily.
#[derive(Default)]
struct Rate {
    last: Option<Instant>,
    average: Option<Duration>,
}

impl Rate {
    fn count(&mut self, now: Instant) {
        if let Some(last) = self.last.replace(now) {
            let gap = now - last;
            // A single long gap is a rest and not a new rate.
            self.average = Some(
                self.average
                    .map_or(gap, |average| (average * 7 + gap.min(average * 2)) / 8),
            );
        }
    }
}

impl FramePacer {
    /// `has_new_picture` tells whether a video shows its next picture now in any case. Where a video is
    /// at least as fast as the limit, frames only come along with its pictures, or the two together
    /// would be faster than either.
    pub fn should_defer(
        &mut self,
        now: Instant,
        minimum_interval: Option<Duration>,
        has_new_picture: bool,
    ) -> bool {
        self.refreshes.count(now);
        if has_new_picture {
            self.pictures.count(now);
        }
        let (Some(interval), Some(last_frame)) = (minimum_interval, self.last_frame) else {
            self.last_frame = Some(now);
            return false;
        };
        let deadline = last_frame + interval;
        let follows_video = self.follows_video(now, interval);
        if now < deadline {
            let early = deadline - now;
            let joins_picture = has_new_picture && early <= interval / PICTURE_SLACK;
            if !joins_picture && (follows_video || early > TOLERANCE) {
                return true;
            }
            // A display is never exactly as fast as the limit. Without giving in a little, being
            // early would add up until a frame is left out.
            let kept = deadline - early.min(interval / 100);
            self.last_frame = Some(if follows_video { now } else { kept });
            return false;
        }
        if follows_video && !has_new_picture {
            return true;
        }
        // The display's next frame can come long after the deadline. Counting on from the deadline keeps
        // the average right. After a real delay, that would be too soon for the next frame.
        let late = now - deadline;
        let refresh = self.refreshes.average.unwrap_or_default() + TOLERANCE;
        let is_steady = !follows_video && late <= refresh.max(interval / 4) && late < interval;
        self.last_frame = Some(if is_steady { deadline } else { now });
        false
    }

    fn follows_video(&self, now: Instant, interval: Duration) -> bool {
        let (Some(last), Some(average)) = (self.pictures.last, self.pictures.average) else {
            return false;
        };
        average <= interval + interval / 20 && now - last < average * 2
    }
}
