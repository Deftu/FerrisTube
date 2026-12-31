use ferristube_innertube::ChatAuthor;
use ferristube_ui::chat::Disguise;

use crate::streamer::{Me, YOU};

impl Disguise for Me {
    fn name(&self) -> &str {
        YOU
    }

    fn is_by(&self, author: &ChatAuthor) -> bool {
        author.channel_id.as_deref().is_some_and(|id| self.has_channel(id)) || self.has_name(&author.name)
    }

    fn leave_out(&self, text: &str) -> Option<String> {
        self.leave_out(text)
    }
}
