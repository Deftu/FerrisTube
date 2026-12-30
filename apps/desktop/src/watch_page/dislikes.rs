use ferristube_innertube::LikeStatus;

use super::WatchPage;

impl WatchPage {
    pub(super) fn is_disliked(&self) -> bool {
        self.details.as_ref().is_some_and(|details| details.like_status == LikeStatus::Disliked)
    }

    pub(super) fn count_your_dislike(&mut self) {
        let is_disliked = self.is_disliked();
        self.dislikes = self.dislikes.take().map(|count| count.with_yours(is_disliked));
    }
}
