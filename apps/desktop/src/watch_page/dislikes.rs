use ferristube_innertube::LikeStatus;
use gpui::SharedString;

use super::WatchPage;

pub struct DislikeCount {
    estimate: u64,
    pub short: SharedString,
    pub exact: SharedString,
}

impl DislikeCount {
    // The service only counts your own dislike later, or never if you don't share it, so it's added here.
    pub fn new(estimate: u64, is_yours_in: bool) -> Self {
        let count = estimate + u64::from(is_yours_in);
        let noun = if count == 1 { "dislike" } else { "dislikes" };
        let exact = format!("{} {noun}, estimated by Return YouTube Dislike", grouped(count));
        Self { estimate, short: short(count).into(), exact: exact.into() }
    }
}

impl WatchPage {
    pub(super) fn is_disliked(&self) -> bool {
        self.details.as_ref().is_some_and(|details| details.like_status == LikeStatus::Disliked)
    }

    pub(super) fn count_your_dislike(&mut self) {
        let is_disliked = self.is_disliked();
        self.dislikes = self.dislikes.take().map(|count| DislikeCount::new(count.estimate, is_disliked));
    }
}

// As short as YouTube writes it, and rounded down like there.
pub fn short(count: u64) -> String {
    let (unit, name) = match count {
        0..1_000 => return count.to_string(),
        1_000..1_000_000 => (1_000, "K"),
        1_000_000..1_000_000_000 => (1_000_000, "M"),
        _ => (1_000_000_000, "B"),
    };
    let (whole, tenth) = (count / unit, count % unit * 10 / unit);
    if whole < 10 && tenth > 0 { format!("{whole}.{tenth}{name}") } else { format!("{whole}{name}") }
}

fn grouped(count: u64) -> String {
    if count < 1_000 { count.to_string() } else { format!("{},{:03}", grouped(count / 1_000), count % 1_000) }
}
