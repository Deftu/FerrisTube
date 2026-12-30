use ferristube_innertube::Comment;
use serde::{Deserialize, Serialize};

pub const MOST: usize = 100;
pub const FILE: &str = "comments.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedComment {
    pub author: String,
    pub text: String,
    pub replies: u32,
}

impl From<Comment> for SavedComment {
    fn from(comment: Comment) -> Self {
        Self { author: comment.author, text: comment.content.text.as_ref().to_owned(), replies: comment.reply_count }
    }
}
