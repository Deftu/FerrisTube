use ferristube_text::{self as text, Text};

// What only works with an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Like,
    Dislike,
    Save,
    SavePlaylist,
    Subscribe,
    Comment,
    RateComment,
    LikePost,
    DislikePost,
    Vote,
    Notifications,
    // Saying that something is of no interest.
    Dismiss,
    // Writing in a live chat.
    Chat,
    // Hearing of a stream or premiere when it starts.
    Remind,
    // YouTube wants to know who watches this video.
    Watch,
}

impl Deed {
    // What stands above the ways to sign in.
    pub fn question(self) -> Text {
        match self {
            Self::Like => text::account::SIGN_IN_LIKE,
            Self::Dislike => text::account::SIGN_IN_DISLIKE,
            Self::Save => text::account::SIGN_IN_SAVE,
            Self::SavePlaylist => text::account::SIGN_IN_SAVE_PLAYLISTS,
            Self::Subscribe => text::account::SIGN_IN_SUBSCRIBE,
            Self::Comment => text::account::SIGN_IN_COMMENT,
            Self::RateComment => text::account::SIGN_IN_RATE_COMMENTS,
            Self::LikePost => text::account::SIGN_IN_LIKE_POSTS,
            Self::DislikePost => text::account::SIGN_IN_DISLIKE_POSTS,
            Self::Vote => text::account::SIGN_IN_VOTE,
            Self::Notifications => text::account::SIGN_IN_NOTIFICATIONS,
            Self::Dismiss => text::account::SIGN_IN_HIDE_SHORTS,
            Self::Chat => text::account::SIGN_IN_CHAT,
            Self::Remind => text::account::SIGN_IN_REMIND,
            Self::Watch => text::account::SIGN_IN_WATCH,
        }
    }
}
